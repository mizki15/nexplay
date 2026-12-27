// Appended to scene.wgsl so every path uses the original fragment shader.
@group(0) @binding(1) var<storage,read> boxes: array<vec4f>;
@group(0) @binding(2) var<storage,read> ids: array<u32>;

@vertex fn vs_objects(@builtin(vertex_index) i:u32, @builtin(instance_index) slot:u32) -> Vertex {
    let id = ids[slot];
    let b = boxes[id];
    let p = vec3f(f32(i & 1u), f32((i >> 1u) & 1u), f32(i >> 2u));
    let world = b.xyz + (2.0*p - 1.0) * vec3f(b.w,b.y,b.w);
    let color = mix(vec3f(0.11,0.32,0.62),vec3f(0.21,0.98,0.89),min(b.y*4.,1.));
    let tint = select(color, vec3f(1.0,0.55,0.19), id % 13u == 3u);
    return Vertex(camera.vp * vec4f(world,1.), world, tint, p);
}
