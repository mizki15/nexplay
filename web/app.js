import init, { Viewer } from "./pkg/nexplay.js";
const status = document.querySelector("pre");
const button = document.querySelector("button");

async function main() {
  if (!navigator.gpu) throw Error("WebGPU が利用できません。localhost と GPU 設定を確認してください。");
  await init();
  const viewer = await Viewer.open(document.querySelector("canvas"));
  status.textContent = "";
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
main().catch(error => status.textContent = String(error));
