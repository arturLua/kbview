struct Globals {
    size: vec2<f32>,
    pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

struct VsIn {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,   // x, y, w, h em pixels
    @location(1) color: vec4<f32>,  // RGBA (não premultiplicado)
    @location(2) radius: f32,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) hsize: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) radius: f32,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let uv = corners[v.vi];
    let px = v.rect.xy + uv * v.rect.zw;
    let ndc = vec2<f32>(px.x / g.size.x * 2.0 - 1.0, 1.0 - px.y / g.size.y * 2.0);

    var o: VsOut;
    o.pos = vec4<f32>(ndc, 0.0, 1.0);
    o.local = (uv - vec2<f32>(0.5, 0.5)) * v.rect.zw;
    o.hsize = v.rect.zw * 0.5;
    o.color = v.color;
    o.radius = v.radius;
    return o;
}

fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(f: VsOut) -> @location(0) vec4<f32> {
    let d = sd_round_box(f.local, f.hsize, f.radius);
    let cover = clamp(0.5 - d, 0.0, 1.0);   // anti-aliasing da borda
    let a = f.color.a * cover;
    return vec4<f32>(f.color.rgb * a, a);   // saída premultiplicada
}
