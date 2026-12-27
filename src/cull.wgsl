struct Camera { vp: mat4x4f, grid: vec4f }
struct Args {
    index_count: u32,
    instance_count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}
@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<storage,read> boxes: array<vec4f>;
@group(0) @binding(2) var<storage,read_write> visible: array<u32>;
@group(0) @binding(3) var<storage,read_write> args: Args;

// Reject only when the AABB lies entirely outside a clip plane.
fn outside(plane: vec4f, center: vec4f, half_size: vec3f) -> bool {
    return dot(plane,center) + dot(abs(plane.xyz),half_size) < -0.0001;
}
@compute @workgroup_size(64)
fn cull(@builtin(global_invocation_id) gid: vec3u) {
    let i = gid.x;
    if i >= arrayLength(&boxes) { return; }
    let b = boxes[i];
    let extent = vec3f(b.w,b.y,b.w);
    let center = vec4f(b.xyz,1.);
    let m = transpose(camera.vp);
    // WebGPU clip space: -w <= x,y <= w and 0 <= z <= w.
    if outside(m[3]+m[0],center,extent) || outside(m[3]-m[0],center,extent)
        || outside(m[3]+m[1],center,extent) || outside(m[3]-m[1],center,extent)
        || outside(m[2],center,extent) || outside(m[3]-m[2],center,extent) { return; }
    visible[atomicAdd(&args.instance_count,1u)] = i;
}
