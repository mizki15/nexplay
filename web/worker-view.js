import {controls} from "./explore.js";
// Keep all animation scheduling, simulation and GPU calls off the UI thread.
// The window only reports focus changes and forwards pause/resume commands.
export function workerView(canvas,height,mode,duration,warmup,button,status,onReady,explore,play){
  const worker=new Worker(new URL("./alpine-worker.js",import.meta.url),{type:"module"});
  let interruptions=0;
  const check=()=>{if(document.hidden || !document.hasFocus()) interruptions++;};
  return new Promise((resolve,reject)=>{
    worker.onerror=e=>reject(Error(e.message));
    worker.onmessage=({data})=>{
      if(data.error) return reject(Error(data.error));
      if(data.ready){
        if(duration){
          onReady();
          check();
          window.addEventListener("blur",check);
          document.addEventListener("visibilitychange",check);
        } else {
          status.textContent="ダブルクリックで全画面表示　 /　 Escで解除";
          if(explore) controls(input=>worker.postMessage({input}));
          button.disabled=false;
          let paused=false;
          button.onclick=()=>{
            paused=!paused;
            worker.postMessage({paused});
            button.textContent=paused?"再開":"一時停止";
          };
        }
        return;
      }
      check();
      worker.terminate();
      resolve({...JSON.parse(data.report),adapter_probe:data.adapter_probe,pacing:"worker",
        browser:navigator.userAgent,dpr:devicePixelRatio,viewport:[innerWidth,innerHeight],interruptions});
    };
    const surface=canvas.transferControlToOffscreen();
    worker.postMessage({canvas:surface,height,mode,duration,warmup,play},[surface]);
  });
}
