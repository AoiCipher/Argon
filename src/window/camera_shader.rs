pub(super) const CAMERA_SHADER: &str = r#"
@group(0) @binding(0) var samp: sampler;
@group(0) @binding(1) var tex: texture_2d<f32>;
// Both vertex stages use the same fit to keep the image and dots aligned.
@group(0) @binding(2) var<storage, read> fit: vec2<f32>;
@group(0) @binding(3) var<storage, read> dots: Dots;

struct Dots {
    pts: array<vec2<f32>>,
}

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let corner = vec2<f32>(-1.0) + vec2<f32>(f32(vi == 1u) * 4.0, f32(vi == 2u) * 4.0);
    var out: VsOut;
    out.pos = vec4<f32>(corner * fit, 0.0, 1.0);
    out.uv = vec2<f32>(corner.x * 0.5 + 0.5, 0.5 - corner.y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Sample unconditionally so texture derivatives remain valid outside the frame.
    let c = textureSample(tex, samp, clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    let inside = all(in.uv >= vec2<f32>(0.0)) && all(in.uv <= vec2<f32>(1.0));
    return select(vec4<f32>(0.08, 0.09, 0.10, 1.0), c, inside);
}

struct DotOut {
    @builtin(position) pos: vec4<f32>,
}

const DOT_SIZE: f32 = 0.004;

@vertex
fn vs_dot(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> DotOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = quad[vi];
    let p = dots.pts[ii];
    let ndc = vec2<f32>(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0) * fit;
    let offset = (c * 2.0 - vec2<f32>(1.0)) * DOT_SIZE * fit;
    var out: DotOut;
    out.pos = vec4<f32>(ndc + offset, 0.0, 1.0);
    return out;
}

@fragment
fn fs_dot() -> @location(0) vec4<f32> {
    return vec4<f32>(0.1, 0.9, 0.4, 1.0);
}
"#;
