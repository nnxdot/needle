// Needle patch (glass trial): the blur behind a region (see backdrop_blur.rs). The idea of a
// backdrop blur comes from GPUI Box (Apache-2.0, see NEEDLE-BACKDROP-BLUR.md); these shaders
// are Needle's own. Compiled at the renderer's start (D3DCompile).

cbuffer Params : register(b0) {
    float4 rect;        // the quad drawn, in the target's pixels: x, y, w, h
    float2 target_size; // the target's size in pixels
    float2 src_texel;   // 1 / the source texture's size
    float2 copy_origin; // composite: where the copy starts on the screen
    float2 copy_size;   // composite: the screen size the blurred texture covers
    float2 direction;   // blur: (1, 0) or (0, 1)
    float opacity;      // composite: element opacity (0 to 1)
    float _pad0;
    float4 shape;       // composite: the region's bounds x, y, w, h
    float4 radii;       // composite: its corners top left, top right, bottom right, bottom left
    float4 mask;        // composite: the content mask x, y, w, h
    float4 weights[3];  // blur: the gaussian's weights, centre first, then 1 to 8 texels out
};

Texture2D<float4> source : register(t0);
SamplerState linear_clamp : register(s0);

struct VertexOut {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

VertexOut blur_vertex(uint id : SV_VertexID) {
    float2 corner = float2(id & 1, id >> 1);
    float2 pixel = rect.xy + corner * rect.zw;
    VertexOut output;
    output.position = float4(pixel / target_size * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    output.uv = corner;
    return output;
}

// A quarter of the size: four bilinear taps, each the mean of 2 x 2 texels, so each new texel
// is the mean of its 4 x 4 block.
float4 blur_down_fragment(VertexOut input) : SV_Target {
    float2 d = src_texel;
    return (source.Sample(linear_clamp, input.uv + float2(-d.x, -d.y)) +
            source.Sample(linear_clamp, input.uv + float2(d.x, -d.y)) +
            source.Sample(linear_clamp, input.uv + float2(-d.x, d.y)) +
            source.Sample(linear_clamp, input.uv + d)) * 0.25;
}

// One direction of a separable gaussian, 17 taps.
float4 blur_fragment(VertexOut input) : SV_Target {
    float2 step = direction * src_texel;
    float4 color = source.Sample(linear_clamp, input.uv) * weights[0].x;
    [unroll] for (int k = 1; k <= 8; k++) {
        float w = weights[k / 4][k % 4];
        color += (source.Sample(linear_clamp, input.uv + step * k) +
                  source.Sample(linear_clamp, input.uv - step * k)) * w;
    }
    return color;
}

float rounded_distance(float2 p) {
    float2 half_size = shape.zw * 0.5;
    float2 q = p - (shape.xy + half_size);
    float r = q.x < 0.0 ? (q.y < 0.0 ? radii.x : radii.w) : (q.y < 0.0 ? radii.y : radii.z);
    float2 d = abs(q) - half_size + r;
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r;
}

struct CompositeOut {
    float4 color : SV_Target0;
    float4 alpha : SV_Target1;
};

// The blurred copy back on the screen, inside the rounded region and the content mask
// (dual-source blend: lerp(dst, blurred, coverage * opacity) for both RGB and alpha, so
// semi-transparent surfaces never double their alpha and faded regions vanish smoothly).
CompositeOut blur_composite_fragment(VertexOut input) {
    float2 p = input.position.xy;
    if (p.x < mask.x || p.y < mask.y || p.x > mask.x + mask.z || p.y > mask.y + mask.w) {
        discard;
    }
    float weight = saturate(0.5 - rounded_distance(p)) * saturate(opacity);
    if (weight <= 0.0) {
        discard;
    }
    float4 color = source.Sample(linear_clamp, (p - copy_origin) / copy_size);
    CompositeOut output;
    output.color = color * weight;
    output.alpha = float4(0.0, 0.0, 0.0, weight);
    return output;
}
