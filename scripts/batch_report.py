"""Build a standalone comparison and export trial-level metrics."""
import csv
from html import escape
import json
import math
from pathlib import Path
from statistics import median
import sys

LABEL = {"A":"Native", "C":"Chrome"}
COST = ["wall_ms","issue_ms","cpu_ms","gpu_ms","wait_ms"]


def paired(rows,interval):
    a,b=f"1/{interval}",f"100/{interval}"
    ratios=[100*(r[b]["fps"]/r[a]["fps"]-1) for r in rows]
    result = {k.replace("_ms","_us"):1000*median(r[b][k]-r[a][k] for r in rows) for k in COST}
    result.update(percent=median(ratios),wins=sum(v>0 for v in ratios),
                  first_1=median(ratios[::2]),first_100=median(ratios[1::2]))
    return result


def ranks(stats):
    draws = [int(key.split("/")[0]) for key in stats["A"] if key.endswith("/32")]
    return {m:sorted(draws,key=lambda d:(-stats[m][f"{d}/32"]["fps"],d)) for m in LABEL}


def compromise(stats):
    rank=ranks(stats)
    def score(d):
        return min(stats[m][f"{d}/32"]["fps"]/stats[m][f"{rank[m][0]}/32"]["fps"] for m in LABEL)
    winner=max(sorted(rank["A"]),key=score)
    return winner,score(winner)


def batch_size(d):
    q,r=divmod(10000,d)
    return f"{q:,}–{q+1:,}" if r else f"{q:,}"


def table(header,rows):
    head="".join(f"<th>{x}</th>" for x in header)
    body="".join("<tr>"+"".join(f"<td>{x}</td>" for x in row)+"</tr>" for row in rows)
    return f"<article><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></article>"


def plot(scan,grid,field):
    x=lambda d: 70+900*math.log10(d)/3
    maximum=max(v[field] for r in scan.values() for v in r.values())
    step=1000 if field=="fps" else 0.025
    high=math.ceil(maximum/step)*step
    scale=1 if field=="fps" else 1000
    y=lambda v: 294-262*v/high
    svg=['<svg viewBox="0 0 1010 349" role="img" aria-label="横軸はドロー数（対数）">']
    for i in range(6):
        v=high*i/5
        svg.append(f'<path d="M70 {y(v)}H970" stroke="#293c54"/><text x="58" y="{y(v)+5}" text-anchor="end">{v*scale:,.0f}</text>')
    for d in (1,2,5,10,20,50,100,200,500,1000):
        svg.append(f'<text x="{x(d)}" y="323" text-anchor="middle">{d:,}</text>')
    for m,color in [("A","#65e7ce"),("C","#ffbd78")]:
        series=[(d,scan[m][f"{d}/32"][field]) for d in grid]
        pts=" ".join(f"{x(d):.1f},{y(v):.1f}" for d,v in series)
        svg.append(f'<polyline points="{pts}" stroke="{color}" stroke-width="2" fill="none"/>')
        for d,v in series:
            svg.append(f'<circle cx="{x(d)}" cy="{y(v)}" r="3.3" fill="{color}"><title>{LABEL[m]}　{d} draws　{v*scale:,.2f}</title></circle>')
    return "".join(svg)+"</svg>"


def render(base):
    def read(name):
        return json.loads((base/name).read_text(encoding="utf8"))

    meta=read("environment.json")
    grid=meta["grid"]
    scan=read("scan.json")
    follow=read("confirm.json")
    order=ranks(follow)
    top=ranks(scan)
    winner,score=compromise(follow)
    paired_rows=[]
    candidates=[]
    panels=[]
    trial_rows=[]
    comparison={}
    for m,label in LABEL.items():
        rows=read(f"confirm/{m}/metrics.json")
        comparison[m]={}
        for phase,records in [("scan",[r for i in range(len(meta["groups"])) for r in read(f"scan{i+1}/{m}/metrics.json")]),("confirm",rows)]:
            for i,r in enumerate(records,1):
                for key,v in r.items():
                    d,s=map(int,key.split("/"))
                    trial_rows.append(dict(phase=phase,mode=m,trial=i,draws=d,sync_interval=s,**v))
        for s in (2,32,128):
            pair=paired(rows,s)
            comparison[m][s]=pair
            paired_rows.append([label,s,f'{pair["wins"]}/{len(rows)}',f'{pair["percent"]:+.2f}%',
                                *[f"{pair[k.replace('_ms','_us')]:+.2f}" for k in COST],
                                f'{pair["first_1"]:+.1f}%',f'{pair["first_100"]:+.1f}%'])
        best=order[m][0]
        value=follow[m][f"{best}/32"]["fps"]
        panels.append(f'<section class="{m}">{label}<h2>{best} draws</h2>{batch_size(best)} 個／回　·　{value:,.0f} fps<br>探索時の首位　{top[m][0]} draws</section>')
    with (base/"trials.csv").open("w",newline="") as f:
        writer=csv.DictWriter(f,fieldnames=trial_rows[0].keys())
        writer.writeheader()
        writer.writerows(trial_rows)
    save=dict(pairs=comparison,confirmed_order=order,scan_order=top,common_draws=winner,retention=score)
    (base/"comparison.json").write_text(json.dumps(save,indent=2),encoding="utf8")
    for d in sorted(order["A"]):
        row=[d,batch_size(d)]
        for m in LABEL:
            v=follow[m][f"{d}/32"]
            row.extend([f'{v["fps"]:,.0f}',f'{v["min_fps"]:,.0f}–{v["max_fps"]:,.0f}'])
        candidates.append(row)
    short=table(["ドロー","個数／回","Native fps","最小–最大","Chrome fps","最小–最大"],candidates)
    delta=table(["環境","同期間隔","100ドローの勝数","速度差","経過","発行","CPU","GPU","待ち","1先行","100先行"],paired_rows)
    times=[]
    for m,label in LABEL.items():
        for s in (2,32,128):
            for d in (1,100):
                v=follow[m][f"{d}/{s}"]
                times.append([label,s,d,f'{v["fps"]:,.0f}',*[f"{v[k]*1000:.2f}" for k in COST],f'{v["max_wait_ms"]:.1f}'])
    absolute=table(["環境","同期間隔","ドロー","fps","経過","発行","CPU","GPU","待ち","最長待ち ms"],times)
    charts=[]
    for field,name in [("fps","処理速度 (fps)"),("cpu_ms","CPU (µs)"),("gpu_ms","GPU (µs)"),("wait_ms","完了待ち (µs)")]:
        charts.append(f'<div data-field="{field}" {"" if field=="fps" else "hidden"}>{plot(scan,grid,field)}</div>')
    all_rows=[]
    for d in grid:
        row=[d,batch_size(d)]
        for m in LABEL:
            v=scan[m][f"{d}/32"]
            row.extend([f'{v["fps"]:,.0f}',*[f"{v[k]*1000:.2f}" for k in ["cpu_ms","gpu_ms","wait_ms"]]])
        all_rows.append(row)
    full=table(["回数","個数／回","Native fps","CPU","GPU","待ち","Chrome fps","CPU","GPU","待ち"],all_rows)
    html=f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>NEXPLAY | バッチサイズの比較</title>
    <style>body{{background:#081121;color:#e2edf9;margin:4vh auto;width:min(95%,1160px);font:16px/1.7 system-ui}}
    h1,h2{{line-height:1.3}}h2{{margin-top:36px}}aside{{display:grid;grid-template-columns:repeat(auto-fit,minmax(255px,1fr));gap:16px}}
    section,select{{padding:16px;border-radius:12px;background:#14263d}}section h2{{color:white;margin:6px 0;font-size:32px}}
    .A,a,b,summary{{color:#65e7ce}}.C{{color:#ffbd78}}p,small{{color:#bbcbdf}}
    article{{overflow:auto}}table{{width:100%;border-collapse:collapse;text-align:right;white-space:nowrap;font-variant-numeric:tabular-nums}}
    th,td{{padding:8px 11px;border-bottom:1px solid #253751}}th{{background:#152941}}tr:hover{{background:#173349}}
    svg{{width:100%}}text{{fill:#b0c5dd;font-size:14px}}summary,select{{cursor:pointer}}select{{padding:8px;color:white}}
    details{{margin:15px 0}}</style>
    <b>NEXPLAY　/　S1b　　1920 × 1080</b>
    <h1>10,000個の立方体を何回に分けて描くか</h1>
    <p>12万三角形、カメラ、描画順を固定。{len(grid)}条件を各{sum(meta['groups'])}巡調べ、両版の上位3候補と1・100ドローを各{meta['repeats']}巡再測定しました。以下は32枚ごとに完了を待つ条件での再測定結果です。</p>
    <aside>{''.join(panels)}<section>両版共通の候補<h2>{winner} draws</h2>{batch_size(winner)} 個／回<br>各版の最高中央値に対し{score*100:.1f}%以上</section></aside>
    <p>首位は再測定候補の中での最高中央値です。試行間のばらつきがあり、未測定の分割数もあるため、わずかな差から優劣は確定できません。</p>
    <h2>探索結果</h2>
    <label>指標 <select onchange="document.querySelectorAll('[data-field]').forEach(el=>el.hidden=el.dataset.field!==this.value)">
    <option value="fps">処理速度 (fps)</option><option value="cpu_ms">CPU (µs)</option>
    <option value="gpu_ms">GPU (µs)</option><option value="wait_ms">完了待ち (µs)</option></select></label>
    　<span class="A">● Native</span>　<span class="C">● Chrome</span>
    {''.join(charts)}<small>横軸はドロー数（対数目盛）。点にカーソルを合わせると数値が表示されます。線は測定点を結んでいます。</small>
    <details><summary>全{len(grid)}条件の数値を見る（時間はµs／枚）</summary>{full}</details>
    <h2>候補の再測定</h2>{short}
    <p>共通候補は各版の最高中央値に対する比率を求め、低い側の比率が最大となる分割数を選びました。個数に幅がある行では余りを分配します。範囲は全試行の最小値と最大値です。</p>
    <h2>100ドローと1ドローの同じ巡での差</h2>
    <p>条件を隣り合わせにし、実行順を交互に反転しました。各巡で100ドローから1ドローを引いた差の中央値です。
    速度差は正なら100ドローが高速、時間は負なら100ドローで短縮。右端の2列は先に測った条件別の速度差です。</p>
    {delta}
    <p>同期間隔は完了を待つまでの枚数。時間はµs／枚。各列で別々に中央値を計算するため、差の合計は一致しない場合があります。</p>
    <details open><summary>同期頻度別の実測値</summary>{absolute}</details>
    <p>CPUは命令作成と送信の合計で、発行ループを含みます。待ちにはGPU実行、転送、完了通知などが重なります。
    GPU列は別試行で計測したレンダーパスの時間です。CPU・GPU・待ちを単純に足し合わせることはできません。</p>
    <p>各試行は{meta['frames']:,}枚、GPUは別途{min(meta['frames'],256)}枚。オフスクリーンの処理速度で、画面の更新頻度や操作遅延は測っていません。
    長い待ちも除外していません。ブラウザの短時間の処理には時刻の丸めが含まれます。</p>
    <a href="trials.csv">試行別CSV</a>　<a href="scan.json">探索</a>　<a href="confirm.json">再測定</a>　
    <a href="comparison.json">差分</a>　<a href="quality.json">画質</a>　<a href="environment.json">測定条件</a>
    <small>　Git {escape(meta['commit'][:10])}</small></html>"""
    (base/"report.html").write_text(html,encoding="utf8")


if __name__=="__main__":
    render(Path(sys.argv[1]))
