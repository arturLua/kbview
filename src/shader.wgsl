struct Globals {
    size: vec2<f32>,
    pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

struct VsIn {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,          // x, y, w, h em pixels
    @location(1) color: vec4<f32>,         // preenchimento RGBA (não premultiplicado)
    @location(2) radius: vec4<f32>,       // raios: sup-esq, sup-dir, inf-dir, inf-esq
    @location(3) border_color: vec4<f32>,  // borda RGBA (não premultiplicado)
    @location(4) border_w: f32,            // espessura em pixels (0 = sem borda)
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) hsize: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) radius: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) border_w: f32,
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
    o.border_color = v.border_color;
    o.border_w = v.border_w;
    return o;
}

fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r4: vec4<f32>) -> f32 {
    // r4 = (sup-esq, sup-dir, inf-dir, inf-esq); y cresce para baixo
    let rside = select(r4.xw, r4.yz, p.x > 0.0);   // (topo, base) do lado escolhido
    let rr = select(rside.x, rside.y, p.y > 0.0);
    let rc = min(rr, min(b.x, b.y));               // nunca maior que meia tecla
    let q = abs(p) - b + vec2<f32>(rc, rc);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - rc;
}

@fragment
fn fs_main(f: VsOut) -> @location(0) vec4<f32> {
    let d = sd_round_box(f.local, f.hsize, f.radius);   // < 0 dentro da tecla
    let cover = clamp(0.5 - d, 0.0, 1.0);               // anti-aliasing da borda externa

    // Faixa da borda: de d = -border_w até d = 0 (cresce para DENTRO, sem mudar o tamanho)
    var m = 0.0;
    if (f.border_w > 0.0) {
        m = clamp(0.5 + d + f.border_w, 0.0, 1.0);
    }

    // Mistura em espaço premultiplicado: preenchimento -> borda
    let fill_pm = vec4<f32>(f.color.rgb * f.color.a, f.color.a);
    let border_pm = vec4<f32>(f.border_color.rgb * f.border_color.a, f.border_color.a);
    return mix(fill_pm, border_pm, m) * cover;
}