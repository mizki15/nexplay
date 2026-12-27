// Send only input changes to the Worker. A blur must cancel held keys.
export function controls(send) {
  const codes=["KeyW","KeyS","KeyD","KeyA","KeyE","KeyQ","ArrowRight","ArrowLeft",
               "ArrowUp","ArrowDown","ShiftLeft","ShiftRight","Space"];
  let keys=0;
  function key(e){
    if(e.type==="keydown" && (e.ctrlKey || e.altKey || e.metaKey)) return;
    const i=codes.indexOf(e.code);
    if(i>=0){
      e.preventDefault();
      if(e.repeat) return;
      if(e.type==="keydown") keys|=1<<i;
      else keys&=~(1<<i);
      send({keys});
    } else if(e.type==="keydown" && !e.repeat && /^Digit[123]$/.test(e.code)){
      send({point:Number(e.code.slice(-1))});
    }
  }
  window.addEventListener("keydown",key);
  window.addEventListener("keyup",key);
  window.addEventListener("blur",()=>{keys=0;send({keys});});
  send({keys,point:1});
}
