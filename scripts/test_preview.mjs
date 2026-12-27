import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {advance} from "../web/preview-clock.js";

assert.equal(advance(5,null,1000),5);
assert.equal(advance(5,100,100),5);
assert.equal(advance(5,100,1100),8);
assert.equal(advance(5,100,125),6.5);
for(const path of process.argv.slice(2)){
  const {samples}=JSON.parse(readFileSync(path));
  let last=null,tick=0,peak=0,raw=0;
  for(const [,now] of samples){
    const next=advance(tick,last,now);
    peak=Math.max(peak,Math.floor(next)-Math.floor(tick));
    if(last!==null) raw=Math.max(raw,(now-last)*0.06);
    assert.ok(next>=tick && Math.floor(next)-Math.floor(tick)<=3);
    tick=next;
    last=now;
  }
  console.log(path,{raw,peak});
}
