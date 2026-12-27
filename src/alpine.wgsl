struct Camera { vp: mat4x4f, eye: vec4f, forward: vec4f, lod: vec4f, actor: vec4f, motion: vec4f }
struct Vertex { pos: vec4f, normal: vec4f }
@group(0) @binding(0) var<uniform> cam: Camera;
@group(0) @binding(1) var<storage,read> vertices: array<Vertex>;
@group(0) @binding(2) var<storage,read> trees: array<vec4f>;
@group(0) @binding(3) var<storage,read> ids: array<u32>;

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) kind: u32,
    @location(3) tint: vec3f,
    @location(4) @interpolate(flat) mask: u32,
}
@vertex fn vs(@builtin(vertex_index) i:u32,@builtin(instance_index) slot:u32)->Out {
    let v=vertices[i];
    var p=v.pos.xyz;
    let kind=u32(v.pos.w);
    var tint=vec3f(v.normal.w);
    if kind==0u {
        let xy=vec2f(sign(p.x),-sign(p.z));
        let right=normalize(cross(cam.forward.xyz,vec3f(0,1,0)));
        let up=cross(right,cam.forward.xyz);
        let ray=cam.forward.xyz+(xy.x*1.777778*right+xy.y*up)*abs(cam.eye.w);
        return Out(vec4f(xy,0.999999,1.),cam.eye.xyz+ray*300.,vec3f(0,1,0),0u,tint,0u);
    }
    if kind>=6u {
        let joint=kind-6u;
        let arm=joint>2u;
        let side=select(-1.,1.,joint%2u==1u);
        let swing=select(cam.motion.y*0.55,0.52,cam.motion.z>0.);
        let angle=select(0.,side*swing*select(1.,-1.,arm)-select(0.,cam.motion.z*0.85,arm),joint!=0u);
        let pivot=select(0.73,1.22,arm);
        let turn=mat2x2f(cos(angle),sin(angle),-sin(angle),cos(angle));
        let yaw=cam.actor.w;
        let rot=mat2x2f(cos(yaw),sin(yaw),-sin(yaw),cos(yaw));
        let yz=turn*(p.yz-vec2f(pivot,0.));
        let xz=rot*vec2f(p.x,yz.y);
        p=cam.actor.xyz+vec3f(xz.x,yz.x+pivot,xz.y);
        let nyz=turn*v.normal.yz;
        let nxz=rot*vec2f(v.normal.x,nyz.y);
        let rgb=u32(v.normal.w);
        tint=vec3f(vec3u(rgb>>16u,(rgb>>8u)&255u,rgb&255u))/255.;
        return Out(cam.vp*vec4f(p,1.),p,vec3f(nxz.x,nyz.x,nxz.y),kind,tint,0u);
    }
    var mask=0u;
    if kind>=4u {
        let packed=ids[slot];
        let id=packed & 65535u;
        mask=packed>>16u;
        let t=trees[id];
        p=p*t.w+t.xyz;
        if kind==5u {
            let hue=f32((id*47u)%31u)/30.;
            tint*=mix(vec3f(0.105,0.235,0.191),vec3f(0.34,0.465,0.20),hue);
            if id%19u==4u {tint*=vec3f(2.25,1.5,0.7);}
        }else{tint*=vec3f(0.33,0.205,0.135);}
    }
    return Out(cam.vp*vec4f(p,1.),p,v.normal.xyz,kind,tint,mask);
}

fn hash(p:vec2f)->f32 {
    // Use integer lattice coordinates: float products lost repeatability
    // across GPU backends as the river moved farther from the origin.
    let cell=bitcast<vec2u>(vec2i(p));
    var x=cell.x*1597334677u+cell.y*3812015801u;
    x=(x^(x>>16u))*2246822519u;
    x=(x^(x>>13u))*3266489917u;
    return f32((x^(x>>16u))>>8u)/16777216.;
}
fn noise(p:vec2f)->f32{
    let i=floor(p);
    let a=fract(p);
    let t=a*a*(3.-2.*a);
    return mix(mix(hash(i),hash(i+vec2f(1,0)),t.x),
               mix(hash(i+vec2f(0,1)),hash(i+vec2f(1,1)),t.x),t.y);
}
const light=vec3f(-0.635,0.673,0.378);
const mist=vec3f(0.88,0.86,0.77);
@fragment fn fs(v:Out)->@location(0) vec4f{
    // Stable screen-space ordered dither. Exactly one mesh owns each
    // sample, so depth writes work without sorting translucent geometry.
    if v.mask!=0u {
        let xy=vec2u(v.clip.xy);
        let rank=(xy.x*3u+xy.y*5u+(xy.y&1u)*4u)&7u;
        if (rank<(v.mask&7u)) != ((v.mask&16u)!=0u) {discard;}
    }
    // Clip overhanging boughs at head height, retaining the solid trunk.
    if cam.motion.x>0. && v.kind==5u {
        let focus=cam.actor.xyz+vec3f(0.,1.13,0.);
        let offset=v.pos-focus;
        let front=dot(offset,-cam.forward.xyz);
        let lateral=length(offset+front*cam.forward.xyz);
        if front> -0.24 && lateral<1.07 {discard;}
    }
    let delta=v.pos-cam.eye.xyz;
    let dir=normalize(delta);
    let dist=length(delta);
    let p=v.pos;
    let n=normalize(v.normal);
    let uv=p.xz;
    if v.kind==0u {
        let h=clamp(dir.y*2.2,0.,1.);
        let sky=mix(mist,vec3f(0.22,0.54,0.79),sqrt(h));
        let cloud=dir.xz/max(0.04,dir.y)*1.3;
        let cover=noise(cloud)+0.45*noise(cloud*3.6)+0.18*noise(cloud*12.);
        return vec4f(mix(sky,vec3f(1.,0.97,0.90),smoothstep(0.9,1.4,cover)*0.8*h),1.);
    }
    var albedo=v.tint;
    let detail=noise(uv*0.45)*0.55+noise(uv*3.5)*0.27+noise(uv*11.)*0.18;
    if v.kind==2u {
        let grass=mix(vec3f(0.26,0.34,0.135),vec3f(0.77,0.69,0.36),detail);
        let stone=mix(vec3f(0.25,0.265,0.31),vec3f(0.65,0.63,0.57),detail);
        let steep=smoothstep(0.3,0.8,1.-n.y+0.02*p.y);
        let shore=1.-smoothstep(0.1,1.3,p.y+detail*0.45);
        let snow=smoothstep(34.,43.,p.y+6.*detail+6.*n.y);
        albedo*=mix(mix(grass,stone,max(steep,shore)),vec3f(1.,1.,1.),snow);
    }
    if v.kind==3u {albedo*=mix(vec3f(0.23,0.25,0.28),vec3f(0.64,0.59,0.5),detail);}
    let sun=max(0.,dot(n,light));
    let ambient=vec3f(0.38,0.49,0.61)*(0.82+0.18*n.y);
    var rgb=albedo*(ambient+sun*vec3f(1.04,0.86,0.59));
    if v.kind==1u {
        let time=cam.forward.w;
        let rip=noise(uv*vec2f(2.,8.)+vec2f(0.,time*2.))+0.5*noise(uv*vec2f(4.,21.)-time);
        let reflection=clamp(1.+dir.y+(rip-0.75)*0.26,0.,1.);
        rgb=mix(vec3f(0.035,0.27,0.32),vec3f(0.52,0.81,0.91),reflection*reflection);
        rgb+=vec3f(0.65,0.65,0.54)*smoothstep(1.23,1.43,rip);
    }
    if cam.motion.x>0. && v.kind<=3u {
        let d=length(p.xz-cam.actor.xz);
        rgb*=1.-0.52*(1.-smoothstep(0.08,0.54,d))*exp(-abs(cam.actor.y-p.y));
    }
    let fog=1.-exp(-0.000039*dist*dist);
    return vec4f(mix(rgb,mist,fog),1.);
}
