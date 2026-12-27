import {advance} from "./preview-clock.js";
import init, { Viewer, Replay } from "./pkg/nexplay.js";

let paused=false, keys=0, flightViewer, playing=false;
async function start({canvas,height,mode,duration,warmup,play}) {
  playing=play;
  await init();
  const adapter=await navigator.gpu.requestAdapter({powerPreference:"high-performance"});
  if (!adapter || adapter.info.isFallbackAdapter) throw Error("Hardware WebGPU required");
  const {vendor,architecture,isFallbackAdapter}=adapter.info;
  const viewer=await Viewer.open_worker(canvas,height);
  viewer.draw(0);
  viewer.alpine(mode);
  flightViewer=viewer;
  if(playing) viewer.spawn_player(1);
  const replay=duration ? Replay.begin(warmup,duration) : null;
  postMessage({ready:true});
  let tick=0,last=null;
  function draw(now){
    try {
      if (replay){
        // Focus/visibility events are collected in the window independently.
        const report=replay.step(viewer,true);
        if(report){
          postMessage({report,adapter_probe:{vendor,architecture,isFallbackAdapter}});
          return;
        }
      } else if(!paused){
        tick=advance(tick,last,now);
        if(playing) viewer.walk(keys,last===null?0:(now-last)/1000);
        else if(keys) viewer.fly(keys,last===null?0:(now-last)/1000);
        viewer.draw(Math.floor(tick));
      }
      last=paused ? null : now;
      requestAnimationFrame(draw);
    } catch(e){ postMessage({error:String(e)}); }
  }
  requestAnimationFrame(draw);
}

onmessage=({data})=>{
  if(data.input){
    if(data.input.keys!==undefined) keys=data.input.keys;
    if(data.input.point) {if(playing) flightViewer.spawn_player(data.input.point);else flightViewer.viewpoint(data.input.point);}
  }
  else if("paused" in data) paused=data.paused;
  else start(data).catch(e=>postMessage({error:String(e)}));
};
