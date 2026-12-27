"""Join the visible display runs with pixel-level transition probes."""
import json
from pathlib import Path
import sys
from statistics import mean

import numpy as np
from PIL import Image

from lod_quality import plan, read, POSES

LABELS = ["即時", "ヒステリシス", "ヒステリシス＋フェード"]


def crop(dest,pose,h):
    # Choose a region containing the most large changes in the abrupt switch.
    indices={(m,t,p):i for i,(m,t,p,_) in enumerate(plan())}
    def load(m,t):
        return read(dest,indices[m,t,pose],h)
    diff=np.abs(np.subtract(load(3,5),load(3,13),dtype=np.int16)).max(axis=2)>8
    edge=h//9
    counts=diff.reshape(9,edge,16,edge).sum(axis=(1,3))
    y,x=np.unravel_index(counts.argmax(),counts.shape)
    x=min(max(x-1,0),13)*edge
    y=min(max(y-1,0),6)*edge
    for m in (3,4):
        for t in range(5,14):
            img=load(m,t)[y:y+3*edge,x:x+3*edge]
            Image.fromarray(img).save(dest/f"crop-{pose}-{m}-{t}.png")


def table(columns,rows):
    head="".join(f"<th>{c}</th>" for c in columns)
    body="".join("<tr>"+"".join(f"<td>{v}</td>" for v in row)+"</tr>" for row in rows)
    return f"<article><table><tr>{head}</tr>{body}</table></article>"


def render(display,quality):
    d=json.loads((display/"summary.json").read_text())
    q=json.loads((quality/"quality.json").read_text())
    pace=[]
    probes=[]
    options=[]
    for h in (1080,2160):
        for m,name in [("A","DX12"),("C","Chrome")]:
            key=f"{m}-{h}"
            label=name+(" · 1080p" if h==1080 else " · 4K")
            a=q[key]
            for mode in (2,3,4):
                k=f"{key}-{mode}"
                s=d["summary"][k]
                runs=[v["fps"] for n,v in d["runs"].items() if n[2:-2]==k]
                pace.append([label,LABELS[mode-2],f'{s["fps"]:.2f}'," / ".join(f"{x:.1f}" for x in runs),
                             *[f"{s[j]:.2f}" for j in ("median_ms","p95_ms","p99_ms","max_ms")],
                             s["over_16_67"],s["frames"]])
                route=[v for n,v in a.items() if n.startswith(f"route-{mode}-")]
                jitter=mean(n for p in POSES for n in a[f"{mode}-{p}"]["jitter"])
                probes.append([label,LABELS[mode-2],f"{jitter:.1f}",
                               *[a[f"{mode}-{p}"]["peak"] for p in POSES],
                               f'{min(x["ssim"] for x in route):.6f}',f'{max(x["rmse"] for x in route):.3f}'])
            for pose in POSES:
                crop(quality/key,pose,h)
                options.append(f'<option value="{key}/{pose}">{label}　地点 {pose}</option>')
    timing=table(["環境","方式","FPS","1巡 / 2巡","中央値","p95","p99","最大 ms","16.67 ms超","区間数"],pace)
    pixels=table(["環境","方式","微振動 平均","急変 最大 300","急変 最大 1500","経路 最低SSIM","最大RMSE"],probes)
    html=f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Alpine Run • LODの切り替え</title>
    <style>
    body{{background:#0c181e;color:#e6f3f1;font:16px/1.8 system-ui;margin:5vh auto;width:min(94%,1150px)}}
    b,a,th{{color:#79e2ca}}h1{{font-size:clamp(32px,5vw,57px);margin:6px auto}}h2{{margin-top:2em}}
    p,small{{color:#b6c9ce}}article{{overflow:auto}}table{{width:100%;white-space:nowrap;text-align:right;border-collapse:collapse;font-variant-numeric:tabular-nums}}
    td,th{{padding:7px 9px;border-bottom:1px solid #35474f}}tr:nth-child(3n+1) td{{background:#172f36}}tr:hover td{{background:#29505b}}
    figure{{display:grid;grid-template-columns:1fr 1fr;gap:12px;margin:10px 0}}img{{width:100%;image-rendering:pixelated}}
    input{{width:100%;accent-color:#7fe3c4}}select{{font:inherit;background:#1a303a;color:white;padding:6px}}
    </style><b>NEXPLAY　 /　 ALPINE RUN</b><h1>LOD切り替えと画面表示</h1>
    <p>固定したカメラで樹木の投影高の判定値だけを12%増やしました。スライダーで切り替えを1段ずつ確認できます。
    変化の多い領域を拡大しています。両側ともヒステリシスは有効です。</p>
    <select id="view" aria-label="実行環境と地点">{''.join(options)}</select>
    <figure><div>フェードなし<img id="before" alt="即座に形が変化"></div>
    <div>フェードあり<img id="after" alt="8段階で移行"></div></figure>
    <input type="range" id="tick" aria-label="フェード進行度" min="5" max="13" value="9">
    <output id="info"></output>
    <h2>ちらつきと形状の差</h2>
    <p>前の画像からRGBのいずれかが8を超えて変化した画素数です。微振動は判定値を±2%の範囲で揺らした平均、
    急変は8段階のうち最も変化が大きい1区間です。解像度ごとに比較してください。
    SSIMとRMSEは通常の経路で高精細画像と比較した2地点の値です。</p>{pixels}
    <h2>画面表示のフレーム間隔</h2>
    <p>1920×1080の画面に表示。4Kは縮小表示です。2秒の準備後に8秒ずつ、順序を反転して2巡。
    送信・表示要求から戻った時刻の間隔をmsで示します。実際にパネルが更新された時刻は測定していません。
    合計FPSは両巡の全区間数を総時間で割った値です。長い停止も含めています。</p>{timing}
    <p><a href="quality.json">画質の全データ</a>　<a href="../{display.name}/summary.json">表示測定の全データ</a></p>
    <script>
    const q={json.dumps(q)}, el=id=>document.getElementById(id);
    function draw(){{
      const [key,p]=el("view").value.split("/"),t=Number(el("tick").value);
      el("before").src=key+"/crop-"+p+"-3-"+t+".png";
      el("after").src=key+"/crop-"+p+"-4-"+t+".png";
      const changed=m=>q[key][m+"-"+p].step[t-6];
      el("info").textContent=(t-5)+" / 8　"+(t===5?"切り替え前":"全画面の変化画素数　左 "+changed(3)+"　右 "+changed(4));
    }}
    el("view").onchange=draw;el("tick").oninput=draw;draw();
    </script></html>"""
    (quality/"report.html").write_text(html,encoding="utf8")
    print(quality/"report.html")


if __name__=="__main__":
    render(*(Path(p) for p in sys.argv[1:]))
