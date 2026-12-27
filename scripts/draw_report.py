"""Render the draw sweep's JSON/CSV artifacts locally, without external assets."""
from html import escape
import json
from pathlib import Path
import sys


def render(base):
    def read(name):
        return json.loads((base/name).read_text(encoding="utf8"))

    data = read("summary.json")
    meta = read("environment.json")
    quality = read("quality.json")
    labels = {"A":"Native", "C":"Chrome"}
    sizes = [1000,4000,10000]
    counts = [1,100,1000,4000,10000]
    height = meta["height"]

    def sample(m,n,d):
        return data[m][f"{n}/{d}"]

    def ms(value):
        return "—" if value is None else f"{value:.4f}"

    def table(head,rows):
        title = "".join(f"<th>{x}</th>" for x in head)
        body = "".join("<tr>"+"".join(f"<td>{x}</td>" for x in row)+"</tr>" for row in rows)
        return f"<article><table><thead><tr>{title}</tr></thead><tbody>{body}</tbody></table></article>"

    def gain(m,n):
        return sample(m,n,1)["fps"]/sample(m,n,n)["fps"]

    def mark(m):
        return f'<span class="{m}">{labels[m]}</span>'

    largest = max(t["fps"] for values in data.values() for t in values.values())

    def bar(value,m):
        return (f'<div class="bar"><i class="{m}" style="width:{value*100/largest:.2f}%"></i>'
                f'<strong>{value:,.0f}</strong></div>')

    paired = []
    for n in sizes:
        for m in labels:
            paired.append([f"{n:,}",mark(m),f"{12*n:,}",bar(sample(m,n,n)["fps"],m),
                           bar(sample(m,n,1)["fps"],m),f"{gain(m,n):.2f}×"])
    instancing = table(["立方体","環境","三角形","個別描画 fps","一括描画 fps","速度比"],paired)
    fixed = []
    for d in counts:
        for m in labels:
            v = sample(m,10000,d)
            fixed.append([f"{d:,}",mark(m),f"{v['fps']:,.1f}",ms(v["issue_ms"]),
                          ms(v["encode_ms"]),ms(v["submit_ms"]),ms(v["wait_ms"]),ms(v["gpu_ms"])])
    breakdown = table(["ドロー数","環境","fps","発行ループ","命令作成全体","送信","完了待ち","GPU描画"],fixed)

    geometry = []
    for n in sizes:
        for m in labels:
            v = sample(m,n,1)
            geometry.append([f"{n:,}",mark(m),f"{12*n:,}",ms(v["issue_ms"]),
                             ms(v["gpu_ms"]),f"{v['fps']:,.1f}"])
    geometry_table = table(["立方体","環境","三角形","発行ループ","GPU描画","fps"],geometry)
    detail = []
    for m in labels:
        for key,v in data[m].items():
            n,d = key.split("/")
            detail.append([mark(m),n,d,f"{v['min_fps']:,.1f}",f"{v['fps']:,.1f}",
                           f"{v['max_fps']:,.1f}",ms(v["issue_ms"]),ms(v["gpu_ms"]),f'{v["max_wait_ms"]:.2f}'])
    ranges = table(["環境","立方体","ドロー数","最低fps","中央値","最高fps","発行ループ","GPU描画","最長待ち ms"],detail)
    downloads = []
    for i in range(1,meta["rounds"]+1):
        files = "　".join(f'<a href="{i}/{m}/{file}">{label} {name}</a>'
                         for m,label in labels.items()
                         for file,name in [("frames.csv","CPU"),("gpu.csv","GPU"),("run.json","JSON")])
        downloads.append(f"<li>{files}</li>")
    images = []
    for n in sizes:
        links = []
        for tick in (0,600,1800):
            paths = [("Native","A/"),("Chrome","C/"),("差分","diff-")]
            links.append(f"tick {tick}　"+"　".join(
                f'<a href="quality/{p}{n}-{tick}.png">{label}</a>' for label,p in paths))
        images.append(f'<section><img src="quality/A/{n}-0.png" alt="立方体{n}個">'
                      f'<b>{n:,} 個</b><br>'+"<br>".join(links)+"</section>")
    checks = [metric for group in quality.values() for metric in group.values()]
    if len(checks)!=9 or not all(q["passed"] for q in checks):
        raise ValueError("Incomplete image validation")
    worst = {m:max(v["max_wait_ms"] for v in data[m].values()) for m in labels}
    html = f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>NEXPLAY | ドローコール比較</title>
    <style>
    body{{background:#071120;color:#edf5ff;font:16px/1.75 system-ui;margin:5vh auto;width:min(94%,1100px)}}
    h1{{font-size:clamp(24px,4vw,40px);line-height:1.4}}h2{{margin-top:2em}}
    a,b,.A,summary{{color:#6ce7d2}}.C{{color:#ffc286}}p,small{{color:#b9cce2}}
    article{{overflow:auto}}table{{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums;
    white-space:nowrap;text-align:right}}td,th{{padding:9px 12px;border-bottom:1px solid #293954}}
    th{{background:#14243b}}tr:nth-child(4n+3),tr:nth-child(4n+4){{background:#0e1c31}}
    .bar{{position:relative;min-width:150px}}i{{background:currentColor;opacity:.29;position:absolute;
    inset:0 auto 0 0;border-radius:3px}}strong{{position:relative;padding:0 6px}}
    aside{{display:grid;grid-template-columns:repeat(auto-fit,minmax(290px,1fr));gap:15px}}
    section{{background:#122139;border-radius:10px;padding:14px;font-size:14px}}
    img{{width:100%;border-radius:6px}}summary{{cursor:pointer}}li{{margin:8px 0}}
    </style>
    <b>NEXPLAY　 /　 S1・S1b・S2</b>
    <h1>ドローコールとインスタンシング</h1>
    <p>{height*16//9} × {height}　·　オフスクリーン　·　{meta['frames']:,} 枚 × {meta['rounds']} 巡　
    ·　32枚ごとに完了待ち</p>
    <h2>立方体を1回にまとめる効果</h2>
    <p>10,000個をまとめると、個別描画に対する処理速度は
    <b>Nativeで{gain('A',10000):.2f}倍</b>、<b class="C">Chromeで{gain('C',10000):.2f}倍</b>でした。
    同じ個数の比較ではモデル、カメラ、三角形数、描画順を固定しています。</p>
    {instancing}
    <h2>12万三角形を何回に分けて描くか</h2>
    <p>立方体は10,000個で固定。時間はすべてミリ秒／フレームです。発行ループは命令作成全体に含まれます。
    GPU描画は別試行で取得し、CPUの完了待ちと重なるため足し合わせません。</p>
    {breakdown}
    <h2>1ドローで描く量を変えた場合</h2>
    <p>立方体数とともに頂点数や画面上の重なり方も変わります。三角形1枚当たりの単独コストは求めていません。</p>
    {geometry_table}
    <h2>画質の確認</h2>
    <p>各環境で分割前後の画素が一致。両環境間の9組で最小SSIMは
    {min(q['ssim'] for q in checks):.7f}、最大RGB RMSEは{max(q['rmse'] for q in checks):.4f}（8 bit）。</p>
    <aside>{''.join(images)}</aside>
    <h2>測定条件と元データ</h2>
    <p>各巡で{meta['warmup_ms']/1000:g}秒の準備運転後、条件ごとに32枚を除外。
    各値は巡ごとの平均時間または処理速度の中央値です。GPUは各条件・各巡で別に
    {min(256,meta['frames'])}枚を計測しました。短時間の処理はブラウザの時計の精度により0と記録される場合があります。
    画面表示のFPSや操作遅延は測定していません。</p>
    <p>1回の完了待ちの最長値はNativeで{worst['A']:.2f} ms、Chromeで{worst['C']:.2f} msでした。
    長い待ちを含む試行も除外せずに集計しています。最長待ちは全試行を通じた最大値です。</p>
    <details><summary>全条件のばらつきを確認</summary>{ranges}</details>
    <ol>{''.join(downloads)}</ol>
    <a href="environment.json">環境</a>　<a href="quality.json">画像差分</a>　
    <a href="summary.json">集計値</a>　<small>Git {escape(meta['commit'][:10])}</small></html>"""
    (base/"report.html").write_text(html,encoding="utf8")


if __name__=="__main__":
    render(Path(sys.argv[1]))
