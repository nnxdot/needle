//! Needle patch (glass trial): the blur behind a region (`Scene::backdrop_blurs`, painted with
//! `Window::paint_backdrop_blur`). The idea comes from GPUI Box (crate `gpui-box` 0.1.1,
//! Apache-2.0, https://github.com/fran0220/gpui-box), whose Metal and WGPU renderers do it;
//! this DirectX pass is Needle's own (see NEEDLE-BACKDROP-BLUR.md).
//!
//! For each region, at its place in the draw order: the screen painted so far is copied in
//! the region (and a margin for the blur's reach), made 4 times smaller, blurred with a
//! separable gaussian (1 to 3 rounds of 17 taps each way), and drawn back inside the region's
//! rounded corners and content mask. Only the regions that ask for it; nothing when none does.
//! With `NEEDLE_FRAME_LOG` on, the whole frame and the blurs are timed on the graphics chip.

use super::*;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::core::PCSTR;

const SOURCE: &str = include_str!("backdrop_blur.hlsl");
/// The blurred copy is this many times smaller each way.
const DOWN: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Params {
    rect: [f32; 4],
    target_size: [f32; 2],
    src_texel: [f32; 2],
    copy_origin: [f32; 2],
    copy_size: [f32; 2],
    direction: [f32; 2],
    opacity: f32,
    _pad0: f32,
    shape: [f32; 4],
    radii: [f32; 4],
    mask: [f32; 4],
    weights: [[f32; 4]; 3],
}

struct Target {
    texture: ID3D11Texture2D,
    srv: [Option<ID3D11ShaderResourceView>; 1],
    rtv: [Option<ID3D11RenderTargetView>; 1],
}

impl Target {
    fn new(device: &ID3D11Device, width: u32, height: u32, render: bool) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: RENDER_TARGET_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0
                | if render { D3D11_BIND_RENDER_TARGET.0 } else { 0 }) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture))? };
        let texture = texture.context("Creating a blur texture")?;
        let mut srv = None;
        unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut srv))? };
        let mut rtv = None;
        if render {
            unsafe { device.CreateRenderTargetView(&texture, None, Some(&mut rtv))? };
        }
        Ok(Self {
            texture,
            srv: [srv],
            rtv: [rtv],
        })
    }
}

/// Timestamps on the graphics chip, read a few frames later (never waited for).
struct GpuTimer {
    slots: Vec<TimerSlot>,
    next: usize,
}

struct TimerSlot {
    disjoint: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
    /// Each blur's start and end this frame (the first `TIMED_BLURS`).
    blurs: Vec<(ID3D11Query, ID3D11Query)>,
    /// Blurs begun and ended this frame.
    begun: usize,
    ended: usize,
    used: bool,
}

/// Blurs timed in one frame (more are drawn, not timed).
const TIMED_BLURS: usize = 16;
/// Sizes of textures kept (one set for each blurred region's size).
const KEPT_SIZES: usize = 12;

impl GpuTimer {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let query = |kind| -> Result<ID3D11Query> {
            let desc = D3D11_QUERY_DESC {
                Query: kind,
                MiscFlags: 0,
            };
            let mut query = None;
            unsafe { device.CreateQuery(&desc, Some(&mut query))? };
            query.context("Creating a timing query")
        };
        let mut slots = vec![];
        for _ in 0..4 {
            slots.push(TimerSlot {
                disjoint: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
                start: query(D3D11_QUERY_TIMESTAMP)?,
                end: query(D3D11_QUERY_TIMESTAMP)?,
                blurs: (0..TIMED_BLURS)
                    .map(|_| Ok((query(D3D11_QUERY_TIMESTAMP)?, query(D3D11_QUERY_TIMESTAMP)?)))
                    .collect::<Result<Vec<_>>>()?,
                begun: 0,
                ended: 0,
                used: false,
            });
        }
        Ok(Self { slots, next: 0 })
    }
}

pub(super) struct BlurPass {
    vertex: ID3D11VertexShader,
    down: ID3D11PixelShader,
    blur: ID3D11PixelShader,
    composite: ID3D11PixelShader,
    params: [Option<ID3D11Buffer>; 1],
    sampler: [Option<ID3D11SamplerState>; 1],
    over: ID3D11BlendState,
    replace: ID3D11BlendState,
    /// Textures for each region's size (the copy, and the two small ones), the newest last:
    /// panes of several sizes on one screen keep theirs from frame to frame.
    sizes: Vec<(u32, u32, Target, Target, Target)>,
    timer: Option<GpuTimer>,
}

fn compile(entry: &str, target: &str) -> Result<Vec<u8>> {
    let entry = format!("{entry}\0");
    let target = format!("{target}\0");
    let mut blob = None;
    let mut errors = None;
    let done = unsafe {
        D3DCompile(
            SOURCE.as_ptr() as *const _,
            SOURCE.len(),
            PCSTR(c"backdrop_blur.hlsl".as_ptr() as *const u8),
            None,
            None::<&windows::Win32::Graphics::Direct3D::ID3DInclude>,
            PCSTR(entry.as_ptr()),
            PCSTR(target.as_ptr()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut blob,
            Some(&mut errors),
        )
    };
    if let Err(error) = done {
        let text = errors
            .map(|e| unsafe {
                std::ffi::CStr::from_ptr(e.GetBufferPointer() as *const std::ffi::c_char)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_default();
        anyhow::bail!("The blur shader {entry} did not compile: {error} {text}");
    }
    let blob = blob.context("No blur shader")?;
    Ok(unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
            .to_vec()
    })
}

fn blend(device: &ID3D11Device, on: bool) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0].BlendEnable = on.into();
    desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
    desc.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
    desc.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC1_ALPHA;
    desc.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC1_ALPHA;
    desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    let mut state = None;
    unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
    state.context("Creating a blur blend state")
}

impl BlurPass {
    pub(super) fn new(device: &ID3D11Device) -> Result<Self> {
        // Test builds: `NEEDLE_BLUR_FAIL` makes the blur fail to start, to prove today's look.
        #[cfg(debug_assertions)]
        if std::env::var_os("NEEDLE_BLUR_FAIL").is_some() {
            anyhow::bail!("NEEDLE_BLUR_FAIL: the blur is not started (test)");
        }
        let vertex = {
            let bytes = compile("blur_vertex", "vs_4_1")?;
            let mut shader = None;
            unsafe { device.CreateVertexShader(&bytes, None, Some(&mut shader))? };
            shader.context("Creating the blur vertex shader")?
        };
        let pixel = |entry: &str| -> Result<ID3D11PixelShader> {
            let bytes = compile(entry, "ps_4_1")?;
            let mut shader = None;
            unsafe { device.CreatePixelShader(&bytes, None, Some(&mut shader))? };
            shader.context("Creating a blur pixel shader")
        };
        let params = unsafe {
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<Params>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut buffer = None;
            device.CreateBuffer(&desc, None, Some(&mut buffer))?;
            [buffer]
        };
        let sampler = unsafe {
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_ALWAYS,
                BorderColor: [0.0; 4],
                MinLOD: 0.0,
                MaxLOD: D3D11_FLOAT32_MAX,
            };
            let mut output = None;
            device.CreateSamplerState(&desc, Some(&mut output))?;
            [output]
        };
        Ok(Self {
            vertex,
            down: pixel("blur_down_fragment")?,
            blur: pixel("blur_fragment")?,
            composite: pixel("blur_composite_fragment")?,
            params,
            sampler,
            over: blend(device, true)?,
            replace: blend(device, false)?,
            sizes: Vec::new(),
            timer: None,
        })
    }

    fn draw(
        &self,
        context: &ID3D11DeviceContext,
        target: &[Option<ID3D11RenderTargetView>; 1],
        viewport: D3D11_VIEWPORT,
        source: &[Option<ID3D11ShaderResourceView>; 1],
        shader: &ID3D11PixelShader,
        blend: &ID3D11BlendState,
        params: &Params,
    ) -> Result<()> {
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(Some(target), None);
            context.RSSetViewports(Some(&[viewport]));
        }
        super::update_buffer(context, self.params[0].as_ref().unwrap(), &[*params])?;
        unsafe {
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(shader, None);
            context.VSSetConstantBuffers(0, Some(&self.params));
            context.PSSetConstantBuffers(0, Some(&self.params));
            context.PSSetSamplers(0, Some(&self.sampler));
            context.PSSetShaderResources(0, Some(source));
            context.OMSetBlendState(blend, None, 0xFFFFFFFF);
            context.Draw(4, 0);
        }
        Ok(())
    }

    /// Blur what is painted so far under `blur`, on the main render target.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        render_target: &ID3D11Texture2D,
        render_target_view: &[Option<ID3D11RenderTargetView>; 1],
        viewport: &[D3D11_VIEWPORT; 1],
        blur: &BackdropBlur,
    ) -> Result<()> {
        if !blur.opacity.is_finite() || blur.opacity <= 0. {
            return Ok(());
        }
        let (screen_w, screen_h) = (viewport[0].Width, viewport[0].Height);
        let radius = blur.blur_radius.0.max(0.5);
        let shape = blur.bounds;
        let mask = blur.content_mask.bounds;
        let drawn = shape.intersect(&mask);
        if drawn.is_empty() {
            return Ok(());
        }
        // The copy: the region and the blur's reach around it, on the screen.
        let reach = (radius * 2.5).ceil();
        let left = (drawn.origin.x.0 - reach).floor().max(0.) as u32;
        let top = (drawn.origin.y.0 - reach).floor().max(0.) as u32;
        let right = ((drawn.origin.x.0 + drawn.size.width.0 + reach).ceil()).min(screen_w) as u32;
        let bottom =
            ((drawn.origin.y.0 + drawn.size.height.0 + reach).ceil()).min(screen_h) as u32;
        if right <= left || bottom <= top {
            return Ok(());
        }
        let (copy_w, copy_h) = (right - left, bottom - top);
        let (small_w, small_h) = (copy_w.div_ceil(DOWN).max(1), copy_h.div_ceil(DOWN).max(1));
        let index = match self
            .sizes
            .iter()
            .position(|(w, h, ..)| (*w, *h) == (copy_w, copy_h))
        {
            Some(index) => index,
            None => {
                if self.sizes.len() >= KEPT_SIZES {
                    self.sizes.remove(0);
                }
                self.sizes.push((
                    copy_w,
                    copy_h,
                    Target::new(device, copy_w, copy_h, false)?,
                    Target::new(device, small_w, small_h, true)?,
                    Target::new(device, small_w, small_h, true)?,
                ));
                self.sizes.len() - 1
            }
        };
        let sizes = std::mem::take(&mut self.sizes);
        let result = self.blur_with(
            context,
            render_target,
            render_target_view,
            viewport,
            blur,
            (left, top, right, bottom),
            (small_w, small_h),
            (&sizes[index].2, &sizes[index].3, &sizes[index].4),
        );
        self.sizes = sizes;
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(Some(render_target_view), None);
            context.RSSetViewports(Some(viewport));
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn blur_with(
        &self,
        context: &ID3D11DeviceContext,
        render_target: &ID3D11Texture2D,
        render_target_view: &[Option<ID3D11RenderTargetView>; 1],
        viewport: &[D3D11_VIEWPORT; 1],
        blur: &BackdropBlur,
        (left, top, right, bottom): (u32, u32, u32, u32),
        (small_w, small_h): (u32, u32),
        (copy, a, b): (&Target, &Target, &Target),
    ) -> Result<()> {
        if !blur.opacity.is_finite() || blur.opacity <= 0. {
            return Ok(());
        }
        let (screen_w, screen_h) = (viewport[0].Width, viewport[0].Height);
        let radius = blur.blur_radius.0.max(0.5);
        let shape = blur.bounds;
        let mask = blur.content_mask.bounds;
        let drawn = shape.intersect(&mask);
        let (copy_w, copy_h) = (right - left, bottom - top);
        unsafe {
            context.CopySubresourceRegion(
                &copy.texture,
                0,
                0,
                0,
                0,
                render_target,
                0,
                Some(&D3D11_BOX {
                    left,
                    top,
                    front: 0,
                    right,
                    bottom,
                    back: 1,
                }),
            );
        }
        let small_viewport = D3D11_VIEWPORT {
            TopLeftX: 0.,
            TopLeftY: 0.,
            Width: small_w as f32,
            Height: small_h as f32,
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        let small_rect = [0., 0., small_w as f32, small_h as f32];
        let small_size = [small_w as f32, small_h as f32];
        // Smaller.
        self.draw(
            context,
            &a.rtv,
            small_viewport,
            &copy.srv,
            &self.down,
            &self.replace,
            &Params {
                rect: small_rect,
                target_size: small_size,
                src_texel: [1. / copy_w as f32, 1. / copy_h as f32],
                ..Default::default()
            },
        )?;
        // Blurred: the gaussian's spread at the small size, in rounds of at most 4 texels.
        let sigma = (radius / DOWN as f32).max(0.5);
        let rounds = ((sigma / 4.).powi(2)).ceil().clamp(1., 3.);
        let sigma = sigma / rounds.sqrt();
        let mut w = [0f32; 9];
        for (k, w) in w.iter_mut().enumerate() {
            *w = (-((k * k) as f32) / (2. * sigma * sigma)).exp();
        }
        let total = w[0] + 2. * w[1..].iter().sum::<f32>();
        let w = w.map(|x| x / total);
        let weights = [
            [w[0], w[1], w[2], w[3]],
            [w[4], w[5], w[6], w[7]],
            [w[8], 0., 0., 0.],
        ];
        let texel = [1. / small_w as f32, 1. / small_h as f32];
        for _ in 0..rounds as u32 {
            for (from, to, direction) in [(a, b, [1., 0.]), (b, a, [0., 1.])] {
                self.draw(
                    context,
                    &to.rtv,
                    small_viewport,
                    &from.srv,
                    &self.blur,
                    &self.replace,
                    &Params {
                        rect: small_rect,
                        target_size: small_size,
                        src_texel: texel,
                        direction,
                        weights,
                        ..Default::default()
                    },
                )?;
            }
        }
        // Back on the screen, inside the region.
        let r = blur.corner_radii;
        let drawn_back = self.draw(
            context,
            render_target_view,
            viewport[0],
            &a.srv,
            &self.composite,
            &self.over,
            &Params {
                rect: [
                    drawn.origin.x.0,
                    drawn.origin.y.0,
                    drawn.size.width.0,
                    drawn.size.height.0,
                ],
                target_size: [screen_w, screen_h],
                copy_origin: [left as f32, top as f32],
                copy_size: [copy_w as f32, copy_h as f32],
                opacity: blur.opacity.clamp(0., 1.),
                shape: [
                    shape.origin.x.0,
                    shape.origin.y.0,
                    shape.size.width.0,
                    shape.size.height.0,
                ],
                radii: [
                    r.top_left.0,
                    r.top_right.0,
                    r.bottom_right.0,
                    r.bottom_left.0,
                ],
                mask: [
                    mask.origin.x.0,
                    mask.origin.y.0,
                    mask.size.width.0,
                    mask.size.height.0,
                ],
                ..Default::default()
            },
        );
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(Some(render_target_view), None);
            context.RSSetViewports(Some(viewport));
        }
        drawn_back
    }

    /// The frame begins (timed on the graphics chip while the frame log is on).
    pub(super) fn frame_start(&mut self, device: &ID3D11Device, context: &ID3D11DeviceContext) {
        if !crate::frame_log_enabled() {
            return;
        }
        if self.timer.is_none() {
            self.timer = GpuTimer::new(device).log_err();
        }
        let Some(timer) = self.timer.as_mut() else {
            return;
        };
        let slot = &mut timer.slots[timer.next];
        unsafe {
            context.Begin(&slot.disjoint);
            context.End(&slot.start);
        }
        slot.begun = 0;
        slot.ended = 0;
        slot.used = true;
    }

    /// Before and after the blurs of a frame (the time between counts as the blurs').
    pub(super) fn blurs_mark(&mut self, context: &ID3D11DeviceContext, start: bool) {
        let Some(timer) = self.timer.as_mut() else {
            return;
        };
        let slot = &mut timer.slots[timer.next];
        if !slot.used {
            return;
        }
        if start {
            if let Some((begin, _)) = slot.blurs.get(slot.begun) {
                unsafe { context.End(begin) };
                slot.begun += 1;
            }
        } else if slot.ended < slot.begun
            && let Some((_, end)) = slot.blurs.get(slot.ended)
        {
            unsafe { context.End(end) };
            slot.ended += 1;
        }
    }

    /// The frame ends: its timestamps are closed, and an older frame's are read if they are
    /// there (never waited for).
    pub(super) fn frame_end(&mut self, context: &ID3D11DeviceContext) {
        let Some(timer) = self.timer.as_mut() else {
            return;
        };
        let count = timer.slots.len();
        {
            let slot = &mut timer.slots[timer.next];
            if !slot.used {
                return;
            }
            unsafe {
                context.End(&slot.end);
                context.End(&slot.disjoint);
            }
        }
        timer.next = (timer.next + 1) % count;
        // The oldest slot (3 frames ago).
        let slot = &mut timer.slots[timer.next];
        if !slot.used {
            return;
        }
        let read = |query: &ID3D11Query, out: *mut std::ffi::c_void, size: usize| unsafe {
            context
                .GetData(query, Some(out), size as u32, D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32)
                .is_ok()
        };
        let mut disjoint = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        let (mut start, mut end) = (0u64, 0u64);
        // A result not there yet leaves the zeroes: nothing is counted.
        let ok = read(
            &slot.disjoint,
            &mut disjoint as *mut _ as *mut _,
            std::mem::size_of_val(&disjoint),
        ) && read(&slot.start, &mut start as *mut _ as *mut _, 8)
            && read(&slot.end, &mut end as *mut _ as *mut _, 8);
        let mut blur_ticks = 0u64;
        for (begin, finish) in slot.blurs.iter().take(slot.ended) {
            let (mut a, mut b) = (0u64, 0u64);
            if read(begin, &mut a as *mut _ as *mut _, 8)
                && read(finish, &mut b as *mut _ as *mut _, 8)
                && b > a
            {
                blur_ticks += b - a;
            }
        }
        let blurs = slot.ended;
        slot.used = false;
        if !ok || disjoint.Frequency == 0 || disjoint.Disjoint.as_bool() || end <= start {
            return;
        }
        let ms = |ticks: u64| ticks as f64 * 1000. / disjoint.Frequency as f64;
        crate::frame_log_gpu(ms(end - start), ms(blur_ticks), blurs);
    }
}
