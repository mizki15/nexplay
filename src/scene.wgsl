struct Camera { vp: mat4x4f, grid: vec4f }
@group(0) @binding(0) var<uniform> camera: Camera;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
    @location(1) tint: vec3f,
    @location(2) local: vec3f,
}

@vertex fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) id: u32) -> Vertex {
    let p = vec3f(f32(i & 1u), f32((i >> 1u) & 1u), f32(i >> 2u));
    let side = u32(camera.grid.x);
    let scale = 10.0 / camera.grid.x;
    let cell = (vec2f(f32(id % side), f32(id / side)) - (camera.grid.x - 1.0) * 0.5) * scale;
    let h = 0.32 + f32((id * 37u + id * id * 7u + 20261227u) % 17u) * 0.105
        + 2.4 * exp(-dot(cell,cell) * 0.14);
    let xy = cell + (p.xz - 0.5) * 0.89 * scale;
    let world = vec3f(xy.x, p.y * h * sqrt(scale), xy.y);
    let color = mix(vec3f(0.11,0.32,0.62), vec3f(0.21,0.98,0.89), h * 0.27);
    let tint = select(color, vec3f(1.0,0.55,0.19), id % 13u == 3u);
    return Vertex(camera.vp * vec4f(world,1.0), world, tint, p);
}

@fragment fn fs(v: Vertex) -> @location(0) vec4f {
    let n = abs(normalize(cross(dpdx(v.world),dpdy(v.world))));
    let brightness = dot(n, vec3f(0.63,1.0,0.38));
    let edge = smoothstep(0.96,0.99,v.local.y) * (1.0 - n.y);
    let light = brightness * (0.55 + 0.45 * v.local.y) + edge * 0.46;
    return vec4f(v.tint * light + vec3f(0.018,0.025,0.065), 1.0);
}
