struct Instance { mvp: mat4x4f, tint: vec4f }
@group(0) @binding(0) var<storage, read> instances: array<Instance>;
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) local: vec3f,
    @location(1) color: vec3f,
}
@vertex fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) id: u32) -> Vertex {
    let p = vec3f(f32(i & 1u), f32((i >> 1u) & 1u), f32(i >> 2u)) - 0.5;
    return Vertex(instances[id].mvp * vec4f(p, 1.), p, instances[id].tint.rgb);
}
@fragment fn fs(v: Vertex) -> @location(0) vec4f {
    let normal = abs(normalize(cross(dpdx(v.local), dpdy(v.local))));
    let light = dot(normal, vec3f(0.46, 1., 0.74));
    return vec4f(v.color * light * (0.88 + v.local.y * 0.24), 1.);
}
