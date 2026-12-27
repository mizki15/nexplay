struct Camera { vp: mat4x4f, eye: vec4f, forward: vec4f, lod: vec4f, actor: vec4f, motion: vec4f }
struct Draw { indices:u32, count:atomic<u32>, first:u32, base:i32, start:u32 }
@group(0) @binding(0) var<uniform> cam:Camera;
@group(0) @binding(1) var<storage,read> trees:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> ids:array<u32>;
@group(0) @binding(3) var<storage,read_write> draws:array<Draw,3>;

fn outside(p:vec4f,c:vec4f,e:vec3f)->bool{
    return dot(c,p)+dot(e,abs(p.xyz)) < -0.001;
}
// Upper bits carry a shared coverage threshold and the complementary side.
fn emit(level:u32, packed:u32) {
    let slot=atomicAdd(&draws[level].count,1u);
    ids[level*arrayLength(&trees)+slot]=packed;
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
    // Cut away foliage between the follow camera and the avatar.
    if cam.motion.x>0. {
        let line=cam.eye.xz-cam.actor.xz;
        let u=dot(tree.xz-cam.actor.xz,line)/dot(line,line);
        if u>0. && u<1.45 && distance(tree.xz,cam.actor.xz+u*line)<1.65*tree.w+0.32 {return;}
    }
    var level=0u;
    if cam.eye.w>0. {
        let projected=cam.lod.z*8.4*tree.w/(2.*cam.eye.w*max(0.01,dot(m[3],center)));
        if projected<0.19 {level=1u;}
        if projected<0.075 {level=2u;}
        if cam.lod.x>=3. {
            let h=3u*count+3u*id.x;
            let now=u32(cam.lod.y)+1u;
            let last=ids[h];
            var phase=level*8u;
            // Initialize on entry, camera cuts and replay wrap. Duplicate ticks
            // must not advance a fade on high-refresh displays.
            if last!=0u && now>=last && now-last<=6u {
                let old=ids[h+1u];
                let near=0.19*select(1.05,0.95,old==0u);
                let far=0.075*select(1.05,0.95,old<=1u);
                level=select(0u,1u,projected<near)+select(0u,1u,projected<far);
                let goal=level*8u;
                phase=goal;
                if cam.lod.x>=4. {
                    let delta=now-last;
                    let prev=ids[h+2u];
                    phase=clamp(goal,prev-min(prev,delta),prev+delta);
                }
            }
            ids[h]=now;
            ids[h+1u]=level;
            ids[h+2u]=phase;
            level=phase/8u;
            let step=phase%8u;
            if step!=0u {
                let packed=id.x|(step<<16u);
                emit(level,packed);
                emit(level+1u,packed|(1u<<20u));
                return;
            }
        }
    }
    emit(level,id.x);
}
