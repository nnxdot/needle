# Needle patch: backdrop blur (true glass on Windows; branch `win-glass`)

What it adds to this GPUI 0.2.2: `Window::paint_backdrop_blur(bounds, corner_radii,
blur_radius)`. Everything already painted under `bounds` is blurred there, inside the rounded
corners. Only the DirectX renderer (Windows) draws it. The other renderers leave the region as
it is.

- `src/scene.rs`: `BackdropBlur` (a region with a draw order), `Scene::insert_backdrop_blur`,
  its paint operation (replayed with cached views), and the batches split at each blur's draw
  order, so the renderer can blur exactly what is under it.
- `src/window.rs`: `Window::paint_backdrop_blur`, and the frame log's graphics-chip times
  (`NEEDLE_FRAME_LOG`).
- `src/platform/windows/backdrop_blur.rs` and `backdrop_blur.hlsl`: the DirectX pass. It copies
  the region painted so far (with a margin for the blur's reach), makes it 4 times smaller,
  runs 1 to 3 rounds of a separable 17-tap gaussian, and draws it back inside the rounded
  region and content mask. Timestamps on the graphics chip while the frame log is on.
- `src/platform/windows/directx_renderer.rs`: runs each blur before the first batch above it.
- `src/style.rs`, `src/styled.rs`: `Styled::backdrop_blur(radius)`, painted in `Style::paint`
  before the element's shadow and background, so any glass element blurs what is under it.
- `src/window.rs`: `backdrop_blur_available()` (the DirectX blur started; false elsewhere).
- The pass keeps textures for up to 12 region sizes, and times each blur (frame log).
- Test builds only: `NEEDLE_BLUR_FAIL` (the blur does not start), `NEEDLE_GPU_INDEX=<n>`
  (draw on the n-th graphics chip).

## Where the idea comes from

The idea, the API's shape (`Window::paint_backdrop_blur`, the `BackdropBlur` scene region
with a draw order, and the batches split at it) come from **GPUI Box**, crate `gpui-box`
0.1.1, https://github.com/fran0220/gpui-box. GPUI Box has the pass in its Metal and WGPU
renderers, not in DirectX; the DirectX pass and its shaders here are Needle's own.

GPUI Box is licensed under the Apache License, Version 2.0 (the same licence as GPUI, see
`LICENSE-APACHE` in this folder):

> Licensed under the Apache License, Version 2.0 (the "License"); you may not use this file
> except in compliance with the License. You may obtain a copy of the License at
> http://www.apache.org/licenses/LICENSE-2.0
>
> Unless required by applicable law or agreed to in writing, software distributed under the
> License is distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND,
> either express or implied. See the License for the specific language governing permissions
> and limitations under the License.

Changes made: the scene and window parts were rewritten for this GPUI 0.2.2 (its own
patches: the layer "under the glass" and cached views). The renderer pass is new.
