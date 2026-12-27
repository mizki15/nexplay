struct Camera { vp: mat4x4f, eye: vec4f, forward: vec4f }
struct Draw { indices:u32, count:atomic<u32>, first:u32, base:i32, start:u32 }
@group(0) @binding(0) var<uniform> cam:Camera;
@group(0) @binding(1) var<storage,read> trees:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> ids:array<u32>;
@group(0) @binding(3) var<storage,read_write> draws:array<Draw,3>;

fn outside(p:vec4f,c:vec4f,e:vec3f)->bool{
    return dot(c,p)+dot(e,abs(p.xyz)) < -0.001;
}
@compute @workgroup_size(64)
fn select_lod(@builtin(global_invocation_id) id:vec3u){
    let count=arrayLength(&trees);
    if id.x>=count{return;}
    let tree=trees[id.x];
    let center=vec4f(tree.xyz+vec3f(0.,4.2*tree.w,0.),1.);
    let extent=vec3f(1.75,4.2,1.75)*tree.w;
    let m=transpose(cam.vp);
    if outside(m[3]+m[0],center,extent)||outside(m[3]-m[0],center,extent)
       ||outside(m[3]+m[1],center,extent)||outside(m[3]-m[1],center,extent)
       ||outside(m[2],center,extent)||outside(m[3]-m[2],center,extent){return;}
    var level=0u;
    if cam.eye.w>0. {
        let projected=8.4*tree.w/(2.*cam.eye.w*max(0.01,dot(m[3],center)));
        if projected<0.19 {level=1u;}
        if projected<0.075 {level=2u;}
    }
    let slot=atomicAdd(&draws[level].count,1u);
    ids[level*count+slot]=id.x;
}
