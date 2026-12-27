import {controls} from "../web/explore.js";
import assert from "node:assert/strict";
const events={};
global.window={addEventListener:(key,fn)=>{events[key]=fn;}};
const history=[];
controls(x=>history.push(x));
function press(code,type="keydown",meta={}){
  events[type]({type,code,preventDefault(){},...meta});
}
assert.deepEqual(history[0],{keys:0,point:1});
press("KeyW"); press("ShiftLeft"); press("Space");
assert.equal(history.at(-1).keys,1|1024|4096);
press("Space","keyup",{ctrlKey:true});
assert.equal(history.at(-1).keys,1|1024);
press("Digit2");
assert.equal(history.at(-1).point,2);
events.blur();
assert.equal(history.at(-1).keys,0);
press("ArrowRight");
assert.equal(history.at(-1).keys,64);
