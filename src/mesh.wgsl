struct Instance { mvp: mat4x4f, tint: vec4f }
struct Corner { position: vec4f, uv: vec4f }
@group(0) @binding(0) var<storage, read> instances: array<Instance>;
@group(0) @binding(1) var<storage, read> corners: array<Corner>;
@group(0) @binding(2) var albedo: texture_2d<f32>;
@group(0) @binding(3) var filtering: sampler;
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) local: vec3f,
    @location(1) color: vec3f,
    @location(2) uv: vec2f,
}
@vertex fn vs(@builtin(vertex_index) i:u32, @builtin(instance_index) id:u32) -> Vertex {
    let v=corners[i];
    return Vertex(instances[id].mvp*v.position,v.position.xyz,instances[id].tint.rgb,v.uv.xy);
}
@fragment fn fs(v:Vertex) -> @location(0) vec4f {
    let albedoColor=textureSample(albedo,filtering,v.uv);
    if albedoColor.a < 0.5 {discard;}
    let n=normalize(cross(dpdx(v.local),dpdy(v.local)));
    let shade=0.38+0.62*abs(dot(n,normalize(vec3f(0.35,0.85,0.4))));
    return vec4f(albedoColor.rgb*v.color*shade,1.);
}
