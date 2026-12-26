"""Generate a portable, network-free report next to the collected measurements."""
from html import escape
import json
from pathlib import Path
from statistics import median
import sys


def read(path):
    return json.loads(path.read_text(encoding="utf8"))


def report(base):
    env = read(base / "environment.json")
    env.setdefault("height",720)
    result = read(base / "summary.json")
    runs = result["runs"]
    if len(runs) != env["rounds"]:
        raise ValueError("Run set incomplete")
    cards, rows, images = [], [], []
    for m, name in [("A", "Native · DX12"), ("C", "Chrome · WebGPU")]:
        fps = [run[m] for run in runs]
        data = [read(base / str(i+1) / m / "summary.json") for i in range(len(runs))]
        wait = median(d["wait_ms_per_frame"] for d in data)
        cards.append(f"""<section><b>{name}</b><h2>{median(fps):,.1f} <small>fps</small></h2>
        最小 {min(fps):,.1f}　最大 {max(fps):,.1f}<br>
        完了待ち {wait:.3f} ms / frame</section>""")
    for i, run in enumerate(runs, 1):
        quality = read(base / str(i) / "quality.json")
        ssim = min(q["ssim"] for q in quality.values())
        rmse = max(q["rmse"] for q in quality.values())
        order = " → ".join(run["order"])
        rows.append(f"""<tr><td>{i}　{order}</td>
        <td><a href="{i}/A/frames.csv">{run['A']:,.1f}</a></td>
        <td><a href="{i}/C/frames.csv">{run['C']:,.1f}</a></td>
        <td>{run['A']/run['C']:.2f}×</td>
        <td><a href="{i}/quality.json">{ssim:.8f}</a></td><td>{rmse:.5f}</td></tr>""")
        for tick in quality:
            images.append(f"""<details><summary>試行 {i}　·　tick {tick}</summary>
            <div><a href="{i}/A/{tick}.png">A　Native<img loading="lazy" src="{i}/A/{tick}.png"></a>
            <a href="{i}/C/{tick}.png">C　WebGPU<img loading="lazy" src="{i}/C/{tick}.png"></a></div>
            <a href="{i}/diff-{tick}.png">差分画像を表示（等倍）</a></details>""")
    html = f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>NEXPLAY | S1</title><style>
    body{{background:#070c18;color:#e3eaf8;margin:5vh auto;width:min(94%,960px);font:16px/1.75 system-ui}}
    b,a,summary{{color:#6ce7d2}} h1,h2{{line-height:1.2}} h2{{font-size:clamp(26px,4vw,44px);margin:16px 0}}
    small,p{{color:#adbed8}} small{{font-size:16px}} div{{display:grid;grid-template-columns:1fr 1fr;gap:12px}}
    section{{background:#131f34;padding:20px;border-radius:12px}} section+section b{{color:#ffbd7b}}
    table{{border-collapse:collapse;width:100%;text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}}
    article{{overflow:auto}}td,th,details{{border-bottom:1px solid #25334b;padding:10px}}
    td:first-child,th:first-child{{text-align:left}} summary{{cursor:pointer}} img{{width:100%;display:block}}
    @media(max-width:620px){{div{{grid-template-columns:1fr}}}}
    </style><b>NEXPLAY　 /　 S1　·　M1</b><h1>オフスクリーン描画の比較</h1>
    <p>{env['height']*16//9} × {env['height']}　·　100 draws　·　各 {env['frames']:,} フレーム × {len(runs)} 回　·　準備運転 {env['warmup_ms']/1000:g} 秒</p>
    <div>{''.join(cards)}</div>
    <h3>処理速度の中央値比　A / C = {result['A_over_C']:.2f} 倍</h3>
    <p>画面への表示を省き、2フレームごとに1画素を読み戻して完了を待ちました。
    速度には読み戻しと通知の時間が含まれます。完了待ちは各試行のフレーム当たり平均の中央値です。
    画面の更新頻度やGPU単体の速度を表す値ではありません。</p>
    <article><table><tr><th>試行・順序</th><th>A (fps)</th><th>C (fps)</th><th>A / C</th>
    <th>最小 SSIM</th><th>最大 RMSE</th></tr>{''.join(rows)}</table></article>
    <p>fpsのリンクからCSVを開けます。画質判定はSSIM 0.99以上、RGB RMSE 3以下（0〜255）です。</p>
    <h3>同じフレームの画像を比較</h3>{''.join(images)}
    <p><a href="environment.json">実行環境</a>　·　<a href="summary.json">集計データ</a>　·　
    Git {escape(env['commit'][:10])}</p></html>"""
    (base / "report.html").write_text(html, encoding="utf8")


if __name__ == "__main__":
    report(Path(sys.argv[1]))
