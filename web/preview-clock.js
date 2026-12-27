// Presentation can resume far past the last displayed camera pose. Avoid a
// teleport and a history reset in interactive playback. Benchmarks deliberately
// keep their original wall clock, including all missed ticks.
export function advance(tick,last,now){
  if(last===null) return tick;
  return tick+Math.min(50,Math.max(0,now-last))*0.06;
}
