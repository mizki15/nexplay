import {controls} from "./explore.js";
import {advance} from "./preview-clock.js";
import init, { Viewer, Replay } from "./pkg/nexplay.js";
const status = document.querySelector("pre");
const button = document.querySelector("button");
const params = new URLSearchParams(location.search);
const token = params.get("run");
async function send(name, body) {
  const r = await fetch(`/result/${token}/${name}`, {method: "POST", body});
  if (!r.ok) throw Error("Failed to save " + name);
}

// Dedicated short positive control only. Never inject a stall into normal runs.
let controlMs;
function scheduleControl() {
  if (!token || params.get("control")!=="1") return;
  setTimeout(()=>{
    const start=performance.now();
    while(performance.now()-start<1000) { /* synthetic UI work */ }
    controlMs=performance.now()-start;
  },Number(params.get("warmup"))+1500);
}

async function main() {
  if (!navigator.gpu) throw Error("WebGPU が利用できません。localhost と GPU 設定を確認してください。");
  const height = Number(params.get("height") || 720);
  const play=!token && params.has("alpine") && params.has("play");
  const explore=!token && params.has("alpine") && (play || params.has("explore"));
  const paced=params.get("paced")==="1";
  const rounds = token ? Number(params.get("diagnostic")) : 0;
  const preview = document.querySelector("canvas");
  if (params.has("lodDisplay")) {
    preview.width=1920;
    preview.height=1080;
  }
  if (!token) {
    preview.width = height * 16 / 9;
    preview.height = height;
    preview.ondblclick = () => preview.requestFullscreen();
  }
  if(explore) {
    document.getElementById(play?"walk":"flight").hidden=false;
    for(const a of document.querySelectorAll("nav a")) a.href+=play?"&play=1":"&explore=1";
  }
  if (params.get("pacing")==="worker" && (token ? params.has("lodDisplay") : params.has("alpine"))) {
    if (!preview.transferControlToOffscreen) throw Error("OffscreenCanvas が必要です");
    const mode=Number(params.get(token?"lodDisplay":"alpine"));
    if (![0,1,2,3,4].includes(mode)) throw Error("Invalid Alpine mode");
    const duration=token?Number(params.get("duration")):0;
    if(token){
      document.body.classList.add("replay");
      preview.style.width=(preview.width/devicePixelRatio)+"px";
      status.hidden=true;
    } else {
      document.querySelector("header span").textContent="ALPINE RUN　 /　 WORKER";
      document.querySelector("output").textContent=height+"p / LOD "+mode;
      for(const a of document.querySelectorAll("nav a")) a.href+="&alpine="+mode+"&pacing=worker";
      for(const a of document.querySelectorAll("#alpine-links a[href*='alpine']"))
        a.href=a.href.replace("height=1080","height="+height);
    }
    const {workerView}=await import("./worker-view.js");
    const result=await workerView(preview,height,mode,duration,+params.get("warmup"),button,status,scheduleControl,explore,play);
    if(token) await send("run.json",JSON.stringify({...result,controlMs}));
    return;
  }
  await init();
  const probe = token && params.get("pacing")==="profile" ? (await import("./pacing.js")).diagnostics() : null;
  const viewer = await Viewer.open(preview, height, !!probe || rounds > 0 || params.has("sweep") || params.has("batches") || params.has("cull") || params.has("alpine"));
  if (token) {
    const adapter = await navigator.gpu.requestAdapter({powerPreference:"high-performance"});
    const {vendor, architecture, description, device, isFallbackAdapter} = adapter.info;
    if (isFallbackAdapter) throw Error("Software adapter");
    viewer.draw(0);
    if(params.has("playerCheck")){
      viewer.alpine(4);
      const states=[];
      for(let t=0;t<720;t++){
        viewer.player_tick(t);
        states.push(Array.from(viewer.player_state()));
        if([0,105,144,210,298,333,600].includes(t)) await send(t+".bgra",await viewer.capture(t));
      }
      await send("run.json",JSON.stringify(states));
      return;
    }
    if(params.has("flightCheck")){
      viewer.alpine(4);
      for(const [point,tick] of [[1,0],[2,600],[3,1800]]){
        viewer.viewpoint(point);
        for(let i=0;i<30;i++) viewer.fly(1|4|16|64,1/60);
        await send(tick+".bgra",await viewer.capture(tick));
      }
      await send("run.json",JSON.stringify({vendor,architecture}));
      return;
    }
    if (params.has("lodProbe")) {
      const plan=await (await fetch("/plan/"+token)).json();
      let last=-1;
      for(const [i,[mode,tick,pose,scale]] of plan.entries()){
        if(last!==mode){viewer.alpine(mode);last=mode;}
        viewer.lod_probe(pose,scale);
        await send(i+".bgra",await viewer.capture(tick));
      }
      await send("run.json",JSON.stringify({count:plan.length,vendor,architecture}));
      return;
    }
    if (params.has("alpine")) {
      const plan = await (await fetch("/plan/" + token)).json();
      const frames = Number(params.get("frames"));
      let run = {};
      if (!frames) {
        for (const mode of [0,1,2]) {
          viewer.alpine(mode);
          for (const t of plan) {
            await send(mode+"-"+t+".bgra",await viewer.capture(t));
            run[mode+"-"+t] = Array.from(await viewer.tree_ids());
          }
        }
      } else {
        run = JSON.parse(await viewer.alpine_scan(frames,+params.get("warmup"),JSON.stringify(plan)));
      }
      run.browser=navigator.userAgent;
      run.adapter_probe={vendor,architecture,description,device,isFallbackAdapter};
      await send("run.json",JSON.stringify(run));
      return;
    }
    if (params.has("cull")) {
      const plan = await (await fetch("/plan/" + token)).json();
      const frames = Number(params.get("frames"));
      let run = {};
      if (!frames) {
        for (const [n,p] of plan) {
          for (const t of [0,600,1800]) {
            await send(n+"-"+p+"-"+t+".bgra",await viewer.cull_capture(n,p,t));
          }
        }
      } else {
        run = JSON.parse(await viewer.cull_scan(frames,+params.get("warmup"),JSON.stringify(plan)));
      }
      run.browser=navigator.userAgent;
      run.adapter_probe={vendor,architecture,description,device,isFallbackAdapter};
      await send("run.json",JSON.stringify(run));
      return;
    }
    if (params.has("batches")) {
      const plan = await (await fetch("/plan/" + token)).json();
      const frames = Number(params.get("frames"));
      let run = {};
      if (!frames) {
        const draws = Uint32Array.from(plan, entry => entry[0]);
        for (const t of [0,600,1800]) {
          await send(t+".bgra",await viewer.fixed_capture(draws,t));
        }
      } else {
        run = JSON.parse(await viewer.batch_scan(frames,+params.get("warmup"), JSON.stringify(plan)));
      }
      run.browser = navigator.userAgent;
      run.adapter_probe = {vendor, architecture, description, device, isFallbackAdapter};
      await send("run.json",JSON.stringify(run));
      return;
    }
    if (params.has("sweep")) {
      const frames = Number(params.get("frames"));
      let run = {};
      if (frames === 0) {
        for (const n of [1000,4000,10000]) {
          for (const t of [0,600,1800]) {
            await send(n+"-"+t+".bgra",await viewer.checked_capture(n,t));
          }
        }
      } else {
        run = JSON.parse(await viewer.sweep(frames,+params.get("warmup"),+params.get("sweep")));
      }
      run.browser = navigator.userAgent;
      run.adapter_probe = {vendor, architecture, description, device, isFallbackAdapter};
      await send("run.json",JSON.stringify(run));
      return;
    }
    if (rounds) {
      const result = JSON.parse(await viewer.diagnose(+params.get("frames"), +params.get("warmup"), rounds));
      result.browser = navigator.userAgent;
      result.adapter_probe = {vendor, architecture, description, device, isFallbackAdapter};
      await send("run.json", JSON.stringify(result));
      return;
    }
    const duration = Number(params.get("duration"));
    if (duration) {
      document.body.classList.add("replay");
      status.textContent = "表示計測中　" + height + "p　 /　" + duration/1000 + " 秒";
      const replay = Replay.begin(+params.get("warmup"), duration);
      const canvas = document.querySelector("canvas");
      canvas.style.width = (canvas.width / devicePixelRatio) + "px";
      if (params.has("lodDisplay")) {
        viewer.alpine(Number(params.get("lodDisplay")));
        if(params.has("playerRun")) viewer.spawn_player(1);
        status.hidden=true;
      }
      const tracking=params.get("pacing")==="schedule";
      let previous=0,lastSubmission=-Infinity;
      if(tracking) performance.mark("nex-clock");
      scheduleControl();
      const result = await new Promise((resolve,reject) => {
        let first=true;
        if(params.has("playerRun")){
          console.info("player ready",document.visibilityState,document.hasFocus());
          setTimeout(()=>{if(first) reject(Error("Player animation did not start"));},6500);
        }
        function frame(time) {
          try {
            first=false;
            if(tracking){
              const now=performance.now();
              if(previous && now-previous>50) performance.mark("nex-gap-"+(now-previous).toFixed(2));
              previous=now;
            }
            if(paced && time-lastSubmission<10) {
              requestAnimationFrame(frame);
              return;
            }
            lastSubmission=time;
            probe?.begin(time);
            const active = !document.hidden && document.hasFocus();
            const report = replay.step(viewer,active);
            probe?.end(!!report);
            if (report) resolve(JSON.parse(report));
            else requestAnimationFrame(frame);
          } catch(e) { reject(e); }
        }
        requestAnimationFrame(frame);
      });
      if(tracking) performance.mark("nex-finish");
      result.browser = navigator.userAgent;
      result.adapter_probe = {vendor, architecture, description, device, isFallbackAdapter};
      result.controlMs=controlMs;
      result.paced=paced;
      if (probe) result.probe=await probe.collect();
      result.dpr = devicePixelRatio;
      result.viewport = [innerWidth,innerHeight];
      await send("run.json",JSON.stringify(result));
      return;
    }
    for (const tick of [0,600,1800]) await send(tick + ".bgra", await viewer.capture(tick));
    const result = JSON.parse(await viewer.bench(+params.get("frames"), +params.get("warmup")));
    result.browser = navigator.userAgent;
    result.adapter_probe = {vendor, architecture, description, device, isFallbackAdapter};
    await send("run.json", JSON.stringify(result));
    return;
  }
  status.textContent = "ダブルクリックで全画面表示　 /　 Escで解除";
  document.querySelector("output").textContent = (height*16/9) + " × " + height + " / 100 draws";
  const form = document.querySelector("form");
  const settings = {objects: "10000", visible: "50", mode: "2"};
  for (const name of Object.keys(settings)) {
    const field = form.elements.namedItem(name);
    field.value = params.get(name) ?? settings[name];
    if (!field.value) throw Error("未対応の表示条件です");
    settings[name] = field.value;
  }
  const resolution = document.createElement("input");
  resolution.type = "hidden";
  resolution.name = "height";
  resolution.value = height;
  form.appendChild(resolution);
  form.hidden = false;
  if (params.has("alpine")) {
    const mode=Number(params.get("alpine"));
    if (![0,1,2,3,4].includes(mode)) throw Error("alpine must be 0 to 4");
    viewer.alpine(mode);
    document.querySelector("header span").textContent="ALPINE RUN　 /　 WEBGPU";
    document.querySelector("output").textContent=height+"p / "+["全件描画","カリング","即時LOD","ヒステリシス","ヒステリシス＋フェード"][mode];
    form.hidden=true;
    for(const a of document.querySelectorAll("#alpine-links a[href*='alpine']")) {
      a.href=a.href.replace("height=1080","height="+height);
    }
    for(const link of document.querySelectorAll("nav a")) link.href+="&alpine="+mode;
  } else if (params.has("visible")) {
    viewer.visibility(+settings.objects, +settings.visible, +settings.mode);
    document.querySelector("header span").textContent = "WEBGPU　 /　 CULL";
    document.querySelector("output").textContent = height+"p / "+settings.objects+" objects / "+settings.visible+"%";
    for (const link of document.querySelectorAll("nav a")) {
      const url = new URL(link.href);
      for (const [name,value] of Object.entries(settings)) url.searchParams.set(name,value);
      link.href = url.href;
    }
  }
  let keys=0;
  if(explore) controls(input=>{
    if(input.keys!==undefined) keys=input.keys;
    if(input.point) {if(play) viewer.spawn_player(input.point); else viewer.viewpoint(input.point);}
  });
  let running = true, tick = 0, last = null;
  const alpine = params.has("alpine");
  function animate(now) {
    if (paced && alpine && running && last!==null && now-last<10) {
      requestAnimationFrame(animate);
      return;
    }
    if (running) {
      if (alpine) tick = advance(tick,last,now);
      if(play) viewer.walk(keys,last===null?0:(now-last)/1000);
      else if(explore) viewer.fly(keys,last===null?0:(now-last)/1000);
      viewer.draw(Math.floor(tick));
      if (!alpine) tick++;
    }
    last = running ? now : null;
    requestAnimationFrame(animate);
  }
  button.disabled = false;
  button.onclick = () => {
    running = !running;
    button.textContent = running ? "一時停止" : "再開";
  };
  requestAnimationFrame(animate);
}
main().catch(error => {
  status.textContent = String(error);
  if (token) send("error.txt", String(error));
});
