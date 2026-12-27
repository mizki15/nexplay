import init, { Viewer, Replay } from "./pkg/nexplay.js";
const status = document.querySelector("pre");
const button = document.querySelector("button");
const params = new URLSearchParams(location.search);
const token = params.get("run");
async function send(name, body) {
  const r = await fetch(`/result/${token}/${name}`, {method: "POST", body});
  if (!r.ok) throw Error("Failed to save " + name);
}

async function main() {
  if (!navigator.gpu) throw Error("WebGPU が利用できません。localhost と GPU 設定を確認してください。");
  await init();
  const height = Number(params.get("height") || 720);
  const rounds = token ? Number(params.get("diagnostic")) : 0;
  const preview = document.querySelector("canvas");
  if (!token) {
    preview.width = height * 16 / 9;
    preview.height = height;
    preview.ondblclick = () => preview.requestFullscreen();
  }
  const viewer = await Viewer.open(preview, height, rounds > 0 || params.has("sweep") || params.has("batches") || params.has("cull"));
  if (token) {
    const adapter = await navigator.gpu.requestAdapter({powerPreference:"high-performance"});
    const {vendor, architecture, description, device, isFallbackAdapter} = adapter.info;
    if (isFallbackAdapter) throw Error("Software adapter");
    viewer.draw(0);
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
      canvas.style.width = (1280 / devicePixelRatio) + "px";
      const result = await new Promise((resolve,reject) => {
        function frame() {
          try {
            const active = !document.hidden && document.hasFocus();
            const report = replay.step(viewer,active);
            if (report) resolve(JSON.parse(report));
            else requestAnimationFrame(frame);
          } catch(e) { reject(e); }
        }
        requestAnimationFrame(frame);
      });
      result.browser = navigator.userAgent;
      result.adapter_probe = {vendor, architecture, description, device, isFallbackAdapter};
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
  if (params.has("visible")) {
    const p=Number(params.get("visible"));
    if (!Number.isInteger(p)||p<0||p>100) throw Error("visible は0〜100の整数です");
    viewer.visibility(10000,p);
    document.querySelector("output").textContent=height+"p / GPU culling / "+p+"%";
  }
  let running = true, tick = 0;
  function animate() {
    if (running) viewer.draw(tick++);
    requestAnimationFrame(animate);
  }
  button.disabled = false;
  button.onclick = () => {
    running = !running;
    button.textContent = running ? "一時停止" : "再開";
  };
  animate();
}
main().catch(error => {
  status.textContent = String(error);
  if (token) send("error.txt", String(error));
});
