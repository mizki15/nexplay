@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
struct Out { @builtin(position) p: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) id: u32) -> Out {
    let uv = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return Out(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv);
}
@fragment fn fs(v: Out) -> @location(0) vec4f {
    return textureSample(source, linear_sampler, v.uv);
}
