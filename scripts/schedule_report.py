"""Combine comparable Windows thread snapshots without bundling raw traces."""
import json
from pathlib import Path
import sys


def render(paths):
    rows=[]
    details=[]
    for path in paths:
        for src in sorted(path.glob("*/schedule.json")):
            r=json.loads(src.read_text())
            if not r["valid"]: continue
            browser,h,_=src.parent.name.split("-")
            label=f'{browser.title()} · {h}p · '+("負荷軽減" if r.get("paced") else "標準")
            rows.append([label,f'{r["seconds"]:.1f}',f'{r["fps"]:.2f}',f'{r["p99_ms"]:.2f}',
                         f'{r["max_ms"]:.1f}',r["over50"],r["over500"],r["over1000"]])
            for s in r["spans"]:
                if s["ms"]<500: continue
                def fraction(states,code):
                    if not states:return "—"
                    return str(sum(n for k,n in states.items() if k.split("/")[0]==code))+" / "+str(sum(states.values()))
                details.append([label,s["ms"],fraction(s["states"],"5"),
                                fraction(s.get("gpu_states"),"1"),s.get("gpu_switches","—"),
                                s.get("gpu_cpu_ms","—")])
    def table(headers,values):
        return "<article><table>"+"".join("<tr>"+"".join(f"<td>{v}</td>" for v in row)+"</tr>"
            for row in [headers,*sorted(values)])+"</table></article>"
    html="""<!doctype html><html lang="ja"><meta charset="utf-8"><title>NEXPLAY · Windowsの実行待ち</title>
    <style>body{background:#0c1820;color:#def3f2;font:16px/1.8 system-ui;width:min(96%,1120px);margin:4vh auto}
    article{overflow:auto}table{border-collapse:collapse;width:100%;text-align:right;white-space:nowrap}
    td{border-bottom:1px solid #305061;padding:7px 10px}td:first-child{text-align:left}
    tr:first-child,h1{color:#7be0ca}tr:hover{background:#1b3344}p{color:#b8cfdc}</style>
    <h1>Alpine Run　/　Windowsの実行待ち</h1>
    <p>1080pモニターで全画面表示。2160pは縮小表示です。負荷軽減では送信間隔を10 ms以上に制限します。
    FPSは表示要求から戻った回数を使います。停止も含めた平均です。</p>"""
    html+=table(["条件","秒","FPS","p99 ms","最大 ms","50 ms超","500 ms超","1秒超"],rows)
    html+="""<h2>500 ms以上の描画コールバック間隔</h2>
    <p>前後10 msを除いたWindowsの定期サンプルで、各状態の件数 / 全件数を表示します。
    Readyは実行可能、Waitは待機です。GPU欄はGPUプロセス内のCPUスレッドCrGpuMainを指します。
    時間と切り替え回数は区間内の最初と最後のサンプルの差です。識別できなかった項目は「—」です。
    ETWによる連続記録は権限不足で取得できていません。</p>"""
    html+=table(["条件","間隔 ms","描画側 Wait","GPU側 Ready","GPU側 切り替え","GPU側 CPU ms"],details)
    (paths[0]/"report.html").write_text(html+"</html>",encoding="utf8")


if __name__=="__main__":
    render([Path(p) for p in sys.argv[1:]])
