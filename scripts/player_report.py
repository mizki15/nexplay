"""Offline player comparison with synchronized poses and replay telemetry."""
import json
from pathlib import Path
import sys
from player import POSES


def render(root):
    trials=json.loads((root/"summary.json").read_text())
    quality=json.loads((root/"motion.json").read_text())
    states={k:json.loads((root/k/"run.json").read_text()) for k in quality}
    rows=[]
    for h in [1080,2160]:
        for mode in states:
            t=trials[f"{mode}-{h}"]
            if not t["valid"]:
                raise ValueError("Invalid focus")
            cells=[mode.title(),f"{h}p",f'{t["fps"]:.2f}',f'{t["p99_ms"]:.2f}',f'{t["max_ms"]:.2f}',
                   t["over_16_67"],f'{t["player_us"]:.2f}']
            rows.append("<tr>"+"".join(f"<td>{x}</td>" for x in cells)+"</tr>")
    labels=["出発","岩で停止","岩を越える","着地","幹で停止","幹の前でジャンプ","川岸"]
    points="".join(f'<option value="{t}">{t}　{name}</option>' for t,name in zip(POSES,labels))
    seconds=json.loads((root/"version.json").read_text())["seconds"]
    html=f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>Alpine Run · 徒歩探索</title>
    <style>
    body{{background:#0c1a22;color:#eff2ed;font:16px/1.8 system-ui;margin:4vh auto;width:min(94%,1100px)}}
    b,th,a{{color:#74dfc6}}h1{{font-size:clamp(30px,5vw,55px);margin:0}}p{{color:#b9ced3}}
    select{{font:inherit;color:white;background:#193344;border:1px solid #435d69;padding:6px}}
    img{{width:100%;border-radius:12px;margin-top:12px}}output{{display:block;color:#ffc572}}
    article{{overflow:auto}}table{{width:100%;border-collapse:collapse;text-align:right;white-space:nowrap}}
    td,th{{border-bottom:1px solid #314b57;padding:8px}}body{{font-variant-numeric:tabular-nums}}
    </style><b>NEXPLAY　 /　 PLAYER</b><h1>Alpine Run · 徒歩探索</h1>
    <p>同じ入力を12秒間再生した記録です。地点と環境を選ぶと、同じ時刻の画像と位置、衝突履歴を確認できます。</p>
    <select aria-label="時刻" id="pose">{points}</select>
    <select aria-label="環境" id="mode"><option value="native">Native</option><option value="chrome">Chrome</option><option value="edge">Edge</option></select>
    <a id="full"><img id="image" alt="プレイヤーの描画結果"></a>
    <output id="state"></output><output id="score"></output>
    <h2>画面表示の間隔</h2>
    <article><table><tr><th>環境</th><th>描画</th><th>FPS</th><th>p99 ms</th><th>最大 ms</th><th>16.67 ms超</th><th>操作と物理 µs/tick</th></tr>
    {''.join(rows)}</table></article>
    <p>各{seconds}秒。出力は1920×1080、4Kは縮小表示です。ブラウザの遮蔽判定を測定時に無効化し、フォーカス喪失とタイムアウトのない試行を採用しました。
    表示要求から戻った時刻を使います。物理は毎秒120回、入力は毎秒60回です。ブラウザのタイマー精度により短い処理時間には誤差があります。</p>
    <a href="motion.json">画質と軌跡の比較</a>　<a href="summary.json">測定結果</a>
    <script>
    const $=id=>document.getElementById(id),q={json.dumps(quality)},frames={json.dumps({k:{i:v[i] for i in POSES} for k,v in states.items()})};
    function draw(){{
      const m=$("mode").value,t=$("pose").value,s=frames[m][t],v=q[m].images[t];
      $("image").src=$("full").href=m+"/"+t+".png";
      $("state").textContent="座標 "+s.slice(0,3).map(n=>n.toFixed(3)).join(" / ")+"　"+(s[4]?"接地":"空中")+"　この地点での衝突履歴 "+["なし","幹","岩","幹・岩"][s[5]];
      $("score").textContent=v?"Nativeとの比較　SSIM "+v.ssim.toFixed(6)+"　RMSE "+v.rmse.toFixed(4):"基準画像";
    }}
    $("mode").onchange=$("pose").onchange=draw;draw();
    </script></html>"""
    (root/"report.html").write_text(html,encoding="utf8")


if __name__=="__main__":
    render(Path(sys.argv[1]))
