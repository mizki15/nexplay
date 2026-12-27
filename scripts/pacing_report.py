"""Build a portable frame pacing report from one or more pacing directories."""
import json
from pathlib import Path
import sys

from compare import save


def render(paths):
    series=[]
    diagnostics=[]
    controls=[]
    for path in paths:
        for src in sorted(path.glob("**/diagnosis.json")):
            d=json.loads(src.read_text())
            if d["valid"]:
                diagnostics.append(d)
        for src in sorted(path.glob("*/summary.json")):
            d=json.loads(src.read_text())
            h,m,_=src.parent.name.split("-")
            if d["valid"] and m in ("main","worker"):
                target=controls if "control_ms" in d else series
                target.append({**d,"height":int(h),"mode":m,"source":src.parent.name,"batch":src.parent.parent.name})
    series.sort(key=lambda x:(x["height"],x["mode"]))
    if not series:
        raise ValueError("Missing valid trials")
    out=paths[0]
    save(out/"comparison.json",dict(trials=series,diagnoses=diagnostics,controls=controls))
    rows=[]
    tracks=[]
    for x in series:
        label=("1080p" if x["height"]==1080 else "4K")+" · "+("従来" if x["mode"]=="main" else "Worker")
        if sum(y["height"]==x["height"] and y["mode"]==x["mode"] for y in series)>1:
            label+=" · "+x["batch"].split("-")[-1]
        color="#ffb577" if x["mode"]=="main" else "#63e3c1"
        cells=[label,f'{x["seconds"]:.1f}',f'{x["fps"]:.2f}',f'{x["p99_ms"]:.2f}',f'{x["max_ms"]:.2f}',
               x["over_16_67"],x["over50"],x["over500"],x["over1000"]]
        rows.append("<tr>"+"".join(f"<td>{v}</td>" for v in cells)+"</tr>")
        marks=[]
        for start,dt in x["gaps"]:
            xpos=100*start/(x["seconds"]*1000)
            marks.append(f'<i style="left:{xpos}%;height:{min(100,dt/12)}%;background:{color}" title="{start/1000:.2f} s · {dt:.1f} ms"></i>')
        tracks.append(f'<div style="color:{color}">{label}</div><section>{"".join(marks)}</section>')
    detail=[]
    for d in diagnostics:
        detail.append(f'''<h3>{d["height"]}p ／ {d["duration_ms"]/1000:g}秒</h3>
        <p>CPU側の描画呼び出しは最大 {d["cpu_ms"]["max"]:.2f} ms、GPUは最大 {d["gpu_ms"]["max"]:.2f} ms。
        GCは{d["gc_count"]}回、最長 {d["gc_max_ms"]:.2f} ms。</p>''')
        for s in d["stalls"]:
            if s["gap_ms"]>50:
                detail.append(f'''<p>コールバック間隔 {s["gap_ms"]:.1f} ms。直前のCPU経過時間 {s["cpu_wall_ms"]:.2f} ms、
                GPU {s["gpu_ms"]:.2f} ms、GCとの重なり {s["gc_overlap_ms"]:.2f} ms。
                キュー送信後、完了通知をJSで処理するまで {s["completion_callback_ms"]:.1f} ms。
                この値には通知を受け取るスレッドの待ち時間も含まれます。</p>''')
    if controls:
        detail.append("<h2>対照試験 · 人工的な1秒のUI処理</h2><p>各試行の最大間隔。上の長時間集計からは除外しています。</p>")
        for x in controls:
            detail.append(f'<div>{x["height"]}p · {x["mode"]}　{x["max_ms"]:.1f} ms</div>')
    html=f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>NEXPLAY · Chromeのフレーム時間</title>
    <style>
    body{{background:#0e1b22;color:#e3eff1;font:16px/1.8 system-ui;width:min(94%,1140px);margin:4vh auto}}
    h1{{font-size:clamp(30px,5vw,54px);margin:4px auto}}h2{{margin-top:1.6em}}p{{color:#bfced5}}
    a,b,th{{color:#63e3c1}}article{{overflow:auto}}table{{width:100%;text-align:right;white-space:nowrap;border-collapse:collapse}}
    td,th{{border-bottom:1px solid #35464e;padding:8px;font-variant-numeric:tabular-nums}}
    section{{height:62px;position:relative;background:repeating-linear-gradient(90deg,#20353e 0 1px,#152831 1px 10%);margin:3px 0 12px}}
    i{{position:absolute;bottom:0;width:4px;cursor:help;min-height:4px}}
    </style><b>NEXPLAY　 /　 ALPINE RUN　 /　 CHROME</b>
    <h1>画面表示の安定性</h1>
    <p>出力は1920×1080。4Kは縮小表示です。各スレッドで表示要求から戻った時刻の間隔を測定しています。
    パネルの実際の表示更新時刻は含みません。長い停止も残しています。</p>
    <article><table><tr><th>方式</th><th>秒</th><th>FPS</th><th>p99 ms</th><th>最大 ms</th><th>16.67 ms超</th>
    <th>50 ms超</th><th>500 ms超</th><th>1秒超</th></tr>{''.join(rows)}</table></article>
    <h2>50ミリ秒を超えた区間</h2>
    <p>左端が開始、右端が終了です。棒は区間の開始時刻と長さを示します。高さの上限は1.2秒です。棒にマウスを合わせると数値を確認できます。</p>
    {''.join(tracks)}
    {'<h2>別試行のトレース診断</h2>' if detail else ''}{''.join(detail)}
    <a href="comparison.json">集計データと停止時刻</a></html>"""
    (out/"report.html").write_text(html,encoding="utf8")
    print(out/"report.html")


if __name__=="__main__":
    render([Path(p) for p in sys.argv[1:]])
