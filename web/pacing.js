// Only installed in an isolated diagnostic page. Resolve timestamps in queue
// order; never map buffers or wait for the GPU on the animation path.
export function diagnostics() {
  const now=()=>performance.now();
  const frames=[],tasks=[],beats=[],visibility=[];
  let device,query,resolve,read,active,pass,index;
  const capacity=40000, stride=6;
  const request=GPUAdapter.prototype.requestDevice;
  GPUAdapter.prototype.requestDevice=async function(...args) {
    device=await request.apply(this,args);
    if (!device.features.has("timestamp-query")) throw Error("GPU timestamps unavailable");
    query=device.createQuerySet({type:"timestamp",count:stride});
    resolve=device.createBuffer({size:48,usage:GPUBufferUsage.QUERY_RESOLVE|GPUBufferUsage.COPY_SRC});
    read=device.createBuffer({size:48*capacity,usage:GPUBufferUsage.MAP_READ|GPUBufferUsage.COPY_DST});
    return device;
  };
  for(const name of ["beginComputePass","beginRenderPass"]) {
    const original=GPUCommandEncoder.prototype[name];
    GPUCommandEncoder.prototype[name]=function(desc) {
      if(active){
        const first=2*pass++;
        desc={...desc,timestampWrites:{querySet:query,beginningOfPassWriteIndex:first,endOfPassWriteIndex:first+1}};
      }
      return original.call(this,desc);
    };
  }
  const finish=GPUCommandEncoder.prototype.finish;
  GPUCommandEncoder.prototype.finish=function(...args){
    if(active){
      if(pass!==3 || index>=capacity) throw Error("Unexpected Alpine pass count or sample overflow");
      this.resolveQuerySet(query,0,stride,resolve,0);
      this.copyBufferToBuffer(resolve,0,read,index*48,48);
    }
    return finish.apply(this,args);
  };
  for(const [proto,name,key] of [[GPUCanvasContext.prototype,"getCurrentTexture","acquire"],
                                 [GPUQueue.prototype,"submit","submit"]]){
    const fn=proto[name];
    proto[name]=function(...args){
      if(!active) return fn.apply(this,args);
      const start=now();
      const result=fn.apply(this,args);
      active[key]=now()-start;
      if(key==="submit"){
        const row=active;
        row.sent=now();
        this.onSubmittedWorkDone().then(()=>{row.done=now();});
      }
      return result;
    };
  }
  const observer=new PerformanceObserver(list=>{
    for(const e of list.getEntries()) tasks.push([e.startTime,e.duration]);
  });
  observer.observe({type:"longtask"});
  const timer=setInterval(()=>beats.push(now()),20);
  document.addEventListener("visibilitychange",()=>visibility.push([now(),document.visibilityState]));
  return {
    begin(time) {
      index=frames.length;
      if(!index) performance.mark("nexplay-start");
      pass=0;
      active={raf:time,start:now(),acquire:0,submit:0};
    },
    end(last) {
      active.end=now();
      // Replay.step serializes its result on the final call.
      active.final=last;
      frames.push(active);
      active=null;
    },
    async collect(){
      performance.mark("nexplay-end");
      clearInterval(timer);
      await device.queue.onSubmittedWorkDone();
      await read.mapAsync(GPUMapMode.READ,0,48*frames.length);
      const stamps=new BigUint64Array(read.getMappedRange(0,48*frames.length));
      for(const [i,row] of frames.entries()){
        const offset=i*stride;
        row.gpu=Number(stamps[offset+5]-stamps[offset])/1e6;
        row.parts=[0,2,4].map(j=>Number(stamps[offset+j+1]-stamps[offset+j])/1e6);
      }
      read.unmap();
      observer.disconnect();
      return {frames,beats,tasks,visibility};
    }
  };
}
