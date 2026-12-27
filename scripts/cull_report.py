"""Turn GPU visibility measurements into an offline report and trial-level CSV."""
import csv
from html import escape
import json
from pathlib import Path
import sys

RUNTIMES={"A":"Native · DX12","C":"Chrome · WebGPU"}
PATHS={"Direct":"直接描画","Indirect":"Indirectのみ","Culled":"GPUカリング"}


def table(fields,rows):
    head="".join(f"<th>{label}</th>" for label in fields)
    body="".join("<tr>"+"".join(f"<td>{cell}</td>" for cell in row)+"</tr>" for row in rows)
    return f"<article><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></article>"


def graph(data):
    ratios=sorted(map(int,data))
    series=[("vs_Direct","#66e6c8"),("vs_Indirect","#ffbb7e")]
    upper=max(1.25,max(data[str(p)][k]["speedup"] for p in ratios for k,_ in series)*1.1)
    x=lambda p:55+p*6.2
    y=lambda v:225-210*v/upper
    svg=['<svg viewBox="0 0 710 266" role="img" aria-label="視野内の割合とカリングによる速度比">']
    for v in [0,0.5,1,1.5,2,2.5,3]:
        if v>upper:
            break
        color="#96afc6" if v==1 else "#2a3c53"
        svg.append(f'<path d="M55 {y(v)} H675" stroke="{color}"/><text x="45" y="{y(v)+5}" text-anchor="end">{v:g}×</text>')
    for p in ratios:
        svg.append(f'<text x="{x(p)}" y="252" text-anchor="middle">{p}%</text>')
    for k,color in series:
        points=[(p,data[str(p)][k]["speedup"]) for p in ratios]
        line=" ".join(f"{x(p)},{y(v)}" for p,v in points)
        svg.append(f'<polyline points="{line}" fill="none" stroke="{color}" stroke-width="2"/>')
        for p,v in points:
            svg.append(f'<circle cx="{x(p)}" cy="{y(v)}" r="4" fill="{color}"><title>{p}%　{v:.3f}×</title></circle>')
    return "".join(svg)+"</svg>"


def render(base):
    def read(name):
        return json.loads((base/name).read_text(encoding="utf8"))
    env=read("environment.json")
    summary=read("summary.json")
    checks=[q for group in read("quality.json").values() for q in group.values()]
    if len(checks)!=3*len(env["totals"])*len(env["percent"]) or not all(q["passed"] for q in checks):
        raise ValueError("Incomplete quality checks")
    panels=[]
    records=[]
    for n in reversed(env["totals"]):
        panel=[]
        for mode,name in RUNTIMES.items():
            data=summary[str(n)][mode]
            samples=read(f"{n}/{mode}/metrics.json")
            block=len(env["percent"])*len(PATHS)
            if len(samples)!=env["rounds"]*block:
                raise ValueError("Missing trials")
            for i,r in enumerate(samples):
                records.append(dict(runtime=mode,round=i//block+1,position=i%block+1,**r))
            speed=[]
            timings=[]
            for p in env["percent"]:
                row=data[str(p)]
                ratios=[row["vs_"+k] for k in ("Direct","Indirect")]
                speed.append([f"{p}%",f"{n*p//100:,}",*[f'{row[k]["fps"]:,.0f}' for k in PATHS],
                              *[f'{v["speedup"]:.3f}×' for v in ratios],
                              f'{ratios[0]["wins"]}/{env["rounds"]}'])
                for key,label in PATHS.items():
                    r=row[key]
                    timings.append([f"{p}%",label,*[f"{r[field]*1000:.2f}" for field in
                                    ["cpu_ms","compute_ms","render_ms","gpu_ms","wait_ms"]],
                                    f'{r["max_wait_ms"]:.1f}',f'{r["min_fps"]:,.0f}–{r["max_fps"]:,.0f}'])
            speeds=table(["視野内","個数","直接 fps","間接 fps","カリング fps","対直接","対間接","対直接 勝数"],speed)
            costs=table(["視野内","方式","CPU","判定","描画","GPU区間","完了待ち","最長待ち ms","fps 範囲"],timings)
            panel.append(f"""<section><h3>{name}</h3>{graph(data)}{speeds}
            <details><summary>CPU・GPU・完了待ちの内訳（µs／枚）</summary>{costs}</details>
            <a href="{n}/{mode}/run.json">フレーム別JSON</a>　<a href="{n}/{mode}/plan.json">実行順</a></section>""")
        views=[]
        for p in env["percent"]:
            links=[]
            for t in (0,600,1800):
                files="　".join(f'<a href="quality/{path}{n}-{p}-{t}.png">{label}</a>'
                               for path,label in [("A/","Native"),("C/","Chrome"),("diff-","差分")])
                links.append(f"tick {t}　{files}")
            views.append(f'<div><img loading="lazy" src="quality/A/{n}-{p}-0.png" alt="{p}%"><b>{p}%</b>　{n*p//100:,}個<br>'+"<br>".join(links)+"</div>")
        panels.append(f"""<div data-size="{n}" {'' if not panels else 'hidden'}>
        <p>全{n:,}個・{n*12:,}三角形。横軸は視野内の割合、縦軸はカリング時の処理速度を
        <b>直接描画</b> または <em>Indirectのみ</em> で割った値です。1倍を超えるとカリングで高速化します。</p>
        {''.join(panel)}<details><summary>画質検証用の画像を見る</summary><aside>{''.join(views)}</aside></details></div>""")
    with (base/"trials.csv").open("w",newline="") as stream:
        writer=csv.DictWriter(stream,fieldnames=records[0].keys())
        writer.writeheader()
        writer.writerows(records)
    options="".join(f'<option value="{n}">{n:,} 個</option>' for n in reversed(env["totals"]))
    html=f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>NEXPLAY | GPUカリング</title>
    <style>body{{background:#071120;color:#e6effc;margin:4vh auto;width:min(94%,1100px);font:16px/1.75 system-ui}}
    b,a,summary{{color:#66e6c8}}em{{font-style:normal;color:#ffbb7e}}p,small{{color:#b7cbe1}}
    section{{padding:18px;background:#101d32;margin:18px 0;border-radius:15px}}h3{{margin:0}}
    svg{{display:block;margin:auto;width:min(100%,750px)}}text{{fill:#b9cbde;font-size:14px}}
    select,summary{{padding:12px;cursor:pointer}}select{{background:#152a45;color:white;border-radius:6px;font-size:18px}}
    article{{overflow:auto}}table{{border-collapse:collapse;text-align:right;white-space:nowrap;width:100%;font-variant-numeric:tabular-nums}}
    td,th{{border-bottom:1px solid #2a405c;padding:7px 9px}}th,tr:hover{{background:#19304b}}
    aside{{display:grid;grid-template-columns:repeat(auto-fit,minmax(300px,1fr));gap:12px;font-size:14px}}
    img{{width:100%}}</style>
    <b>NEXPLAY　/　1920 × 1080　·　オフスクリーン</b>
    <h1>GPUカリングの効果と処理時間</h1>
    <label>立方体の総数　<select onchange="document.querySelectorAll('[data-size]').forEach(el=>el.hidden=el.dataset.size!==this.value)">{options}</select></label>
    {''.join(panels)}
    <h3>比較の読み方</h3>
    <p>カメラの視野外にある物体を除きます。物体同士の隠れは判定しません。
    直接描画とIndirectのみは全件を1回で描き、GPUカリングは視野内のIDを抽出してIndirectで1回描きます。
    各方式{env['rounds']}巡、速度とCPUは各{env['frames']:,}枚、GPUは別途{min(env['frames'],256)}枚を測定しました。
    fpsと時間は巡ごとの値の中央値、速度比は各巡で計算した比の中央値です。</p>
    <p>CPUは命令作成と送信の合計です。GPU区間はカリング時にCompute開始から描画終了までの経過時間を測り、
    ほかの方式では描画パスのみを測ります。判定と描画の間の処理もGPU区間に含みます。
    計測前のカウンター初期化やドライバー側の検証の全コストは含みません。
    完了待ちとGPU実行は重なります。最長待ちだけは全巡での最大値をmsで表示します。</p>
    <p>各版で3方式の画素が一致し、両版間の{len(checks)}組で最小SSIM {min(q['ssim'] for q in checks):.7f}、
    最大RGB RMSE {max(q['rmse'] for q in checks):.4f}（8 bit）。</p>
    <a href="trials.csv">試行別CSV</a>　<a href="summary.json">集計結果</a>　
    <a href="quality.json">画像差分</a>　<a href="environment.json">測定条件</a>　
    <small>Git {escape(env['commit'][:10])}</small></html>"""
    (base/"report.html").write_text(html,encoding="utf8")


if __name__=="__main__":
    render(Path(sys.argv[1]))
