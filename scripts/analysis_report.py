"""Local HTML reports generated from measured display and diagnostic runs."""
import json
from pathlib import Path
import sys


def render(base):
    data = json.loads((base/"summary.json").read_text())
    content = []
    if "runs" in data:
        title = "画面表示時のフレーム間隔"
        note = ("同じ3Dシーンを指定解像度で描き、1280 × 720 の表示領域に転送。"
                "ネイティブはFIFO、ChromeはrequestAnimationFrameを使い、"
                "アプリが表示処理から戻った時刻の間隔を集計しました。"
                "モニターが実際に表示した枚数は未測定です。")
        heads = ["描画サイズ", "環境", "fps", "P95 (ms)", "P99 (ms)", "最長 (ms)", "飛ばしたtick", "状態"]
        for key,r in sorted(data["runs"].items(),key=lambda x:(x[1]["height"],x[0])):
            label = "DX12" if key.endswith("A") else "Chrome"
            state = "有効" if r["valid"] else "無効（非アクティブ）"
            longest = f"{r['max_ms']:.1f}" if "max_ms" in r else "—"
            content.append((f"{key}/frames.csv", [
                f"{r['width']} × {r['height']}",label,f"{r['fps']:.2f}",f"{r['p95_ms']:.2f}",
                f"{r['p99_ms']:.2f}",longest,str(r["skipped_ticks"]),state]))
        r = next(iter(data["runs"].values()))
        detail = (f"各条件 {r['duration_ms']/1000:g} 秒間の計測。カメラは毎秒60 tick進みます。"
                  "飛ばしたtickがある場合は描画した時系列が異なります。"
                  "同期による上限に近いfpsから、GPUの余力は判断できません。")
    else:
        title = "GPU描画時間と完了待ち"
        note = (f"{data['height']}p・{data['frames']:,} フレーム・各 {data['rounds']} 回。"
                "各欄は試行ごとのフレーム平均の中央値です。時間の単位はミリ秒です。"
                "全条件で2枚ごとに1画素をコピーし、完了を待つ頻度を変更しました。")
        heads = ["条件", "環境", "fps", "経過", "命令作成", "送信", "完了待ち", "GPU描画"]
        names = {"sync2":"2枚ごと","sync32":"32枚ごと","empty2":"描画なし・2枚",
                 "gpu2":"GPU計測・2枚","gpu32":"GPU計測・32枚"}
        for name,label in names.items():
            for mode in "AC":
                if name not in data[mode]:
                    continue
                r = data[mode][name]
                cells = [label,"DX12" if mode=="A" else "Chrome",f"{r['fps']:,.1f}"]
                for field in ["wall_ms","encode_ms","submit_ms","wait_ms","gpu_ms"]:
                    cells.append("—" if r.get(field) is None else f"{r[field]:.4f}")
                content.append((f"{mode}/frames.csv",cells))
        a,b = (data["ratios"][k] for k in ("sync2","sync32"))
        detail = (f"ネイティブ版とChrome版の処理速度の比は、2枚ごとの同期で {a:.2f} 倍、"
                  f"32枚ごとの同期で {b:.2f} 倍。GPU描画はレンダーパスの開始から終了までです。"
                  "完了待ちにはGPU実行と通知が重なるため、両者の単純加算や差し引きはできません。"
                  "GPU計測にはクエリの書き出し処理が加わるため、速度の比較には計測を切った行を使用します。")
    rows = []
    for path,cells in content:
        cells[0] = f'<a href="{path}">{cells[0]}</a>'
        rows.append("<tr>"+"".join(f"<td>{x}</td>" for x in cells)+"</tr>")
    html = f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
    <style>body{{margin:6vh auto;width:min(94%,1050px);background:#071020;color:#eaf1fc;
    font:16px/1.8 system-ui}}a,b{{color:#6ce7d2}}article{{overflow:auto}}
    table{{border-collapse:collapse;width:100%;text-align:right;font-variant-numeric:tabular-nums;
    white-space:nowrap}}td,th{{padding:10px;border-bottom:1px solid #354369}}
    tr:nth-child(even){{background:#11213b}}td:first-child,th:first-child{{text-align:left}}
    p{{color:#bfcee3}}</style><b>NEXPLAY　 /　 S1</b><h1>{title}</h1><p>{note}</p>
    <article><table><tr>{''.join(f'<th>{x}</th>' for x in heads)}</tr>{''.join(rows)}</table></article>
    <p>{detail}</p><a href="summary.json">集計データ</a>　各行のリンクから期間内のCSVを確認できます。</html>"""
    (base/"report.html").write_text(html,encoding="utf8")


if __name__ == "__main__":
    render(Path(sys.argv[1]))
