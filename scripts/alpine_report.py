"""Interactive local comparison with all images referenced relative to the report."""
import csv
from html import escape
import json
from pathlib import Path
import sys

NAMES={"Full":"全件・高精細","Cull":"カリング","LOD":"カリング＋LOD"}


def table(head,rows):
    fields="".join(f"<th>{x}</th>" for x in head)
    body="".join("<tr>"+"".join(f"<td>{x}</td>" for x in row)+"</tr>" for row in rows)
    return f"<article><table><tr>{fields}</tr>{body}</table></article>"


def render(base):
    def read(name):
        return json.loads((base/name).read_text(encoding="utf8"))
    meta=read("environment.json")
    quality=read("quality.json")
    results=read("summary.json")
    panels=[]
    rows=[]
    costs=[]
    records=[]
    for m,name in [("A","Native · DX12"),("C","Chrome · WebGPU")]:
        r=results[m]
        trials=read(f"{m}/metrics.json")
        if len(trials)!=meta["rounds"]:
            raise ValueError("Incomplete results")
        for i,trial in enumerate(trials):
            for key,v in trial.items():
                records.append(dict(runtime=m,round=i+1,mode=key,**v))
        improvement=r["LOD_vs_Cull"]
        panels.append(f"""<section>{name}<strong>{improvement['speedup']:.2f}倍</strong>
        LOD追加で高速化　{improvement['wins']}/{len(trials)}巡<br>
        全件描画に対して {r['LOD_vs_Full']['speedup']:.2f}倍</section>""")
        for key,label in NAMES.items():
            v=r[key]
            rows.append([name,label,f'{v["fps"]:,.1f}',f'{v["min_fps"]:,.1f}–{v["max_fps"]:,.1f}',
                        f'{v["triangles"]:,.0f}'," / ".join(f"{v[k]:.1f}" for k in ["high","medium","low"])])
            costs.append([name,label,*[f"{v[k]*1000:.2f}" for k in
                          ["cpu_ms","compute_ms","render_ms","gpu_ms","wait_ms"]],f'{v["max_wait_ms"]:.2f}'])
    with (base/"trials.csv").open("w",newline="") as f:
        w=csv.DictWriter(f,fieldnames=records[0].keys())
        w.writeheader()
        w.writerows(records)
    speed=table(["環境","方式","fps","最小–最大","三角形／枚","樹木の本数　高 / 中 / 低"],rows)
    times=table(["環境","方式","CPU","判定","描画","GPU区間","完了待ち","最長待ち ms"],costs)
    checks=[]
    for tick in meta["ticks"]:
        q=quality[str(tick)]
        line=[str(tick)+(" *" if tick in meta["holdout"] else "")]
        for m in "AC":
            v=q[m+"_lod"]
            line.extend([f'{v["ssim"]:.6f}',f'{v["rmse"]:.3f}',f'{q[m+"_changed_pct"]:.3f}%'])
        line.append(f'{q["cross_LOD"]["ssim"]:.6f}')
        checks.append(line)
    qtable=table(["tick","Native SSIM","RMSE","差分率","Chrome SSIM","RMSE","差分率","環境間SSIM"],checks)
    comparisons=[r[m+"_lod"] for r in quality.values() for m in "AC"]
    worst=min(meta["ticks"],key=lambda t:quality[str(t)]["A_lod"]["ssim"])
    options="".join(f'<option value="{t}" {"selected" if t==worst else ""}>{t}</option>' for t in meta["ticks"])
    html=f"""<!doctype html><html lang="ja"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <title>NEXPLAY · Alpine Run</title>
    <style>
    body{{background:#09151c;color:#ecf4f2;font:16px/1.7 system-ui;width:min(94%,1120px);margin:4vh auto}}
    h1{{font-size:clamp(36px,5vw,64px);margin:4px 0;letter-spacing:-.04em}}h2{{margin-top:2em}}
    a,b,summary{{color:#7be0c7}}p,small{{color:#b4c9d0}}aside{{display:grid;grid-template-columns:repeat(auto-fit,minmax(250px,1fr));gap:14px}}
    section{{background:#142934;padding:18px;border-radius:12px}}strong{{display:block;color:#82e5c9;font-size:36px}}
    section+section strong{{color:#ffcb83}}article{{overflow:auto}}table{{border-collapse:collapse;text-align:right;width:100%;white-space:nowrap;font-variant-numeric:tabular-nums}}
    th,td{{padding:8px 12px;border-bottom:1px solid #29444b}}th,tr:hover{{background:#183039}}
    summary,select,button{{cursor:pointer}}select,button{{font:inherit;color:white;background:#17323c;border:1px solid #427384;padding:4px 10px;border-radius:6px}}
    nav{{display:flex;align-items:center;gap:12px;flex-wrap:wrap}}
    #stage{{aspect-ratio:16/9;position:relative;margin:16px 0;overflow:hidden;border-radius:8px;background:#142934}}
    img{{width:100%;position:absolute;inset:0}}#divider{{position:absolute;height:100%;width:2px;background:white;pointer-events:none}}
    input{{width:100%;accent-color:#7be0c7}}output{{display:block;margin:10px 0;font-variant-numeric:tabular-nums}}
    </style><b>NEXPLAY　 /　 GPU VISIBILITY</b><h1>Alpine Run</h1>
    <p>1920 × 1080　·　樹木1,024本　·　オフスクリーン　·　{meta['frames']:,}枚 × {meta['rounds']}巡</p>
    <aside>{''.join(panels)}</aside>
    <h2>同じ地点の画質を比較</h2>
    <nav><select id="mode" aria-label="実行環境"><option value="A">Native</option><option value="C">Chrome</option></select>
    <label>tick　<select id="tick">{options}</select></label>
    <select id="compare" aria-label="表示方法"><option value="split">左 LODなし ／ 右 LODあり</option>
    <option value="diff">絶対差分 ×4</option><option value="0">全件描画</option><option value="1">カリングのみ</option>
    <option value="2">カリング＋LOD</option></select></nav>
    <div id="stage"><img id="right" alt="比較画像"><img id="left" alt="高精細画像"><div id="divider"></div></div>
    <input type="range" id="split" value="50" aria-label="境界を左右に動かす">
    <output id="stats"></output>
    <nav><a id="high">高精細PNG</a><a id="low">LOD適用PNG</a><a id="diff">差分PNG</a></nav>
    <p>初期表示はNativeのSSIMが最も低い地点です。LOD比較はSSIM 0.99以上かつRGB RMSE 3以下で
    {sum(q['passed'] for q in comparisons)}/{len(comparisons)}組が合格。差分率は8 bit RGBのいずれかの値が8を超えて変わった画素の割合です。</p>
    <details><summary>全地点の数値（* はLODの調整に使わなかった地点）</summary>{qtable}</details>
    <h2>処理速度と描画量</h2>{speed}
    <p>三角形数は地形、川、空、岩も含む送信数の平均です。樹木は1本あたり高2,336、中980、低300三角形です。
    速度比は各巡での比の中央値で、各方式のfps中央値を割った値とは異なる場合があります。</p>
    <h2>処理時間（µs／枚）</h2>{times}
    <p>CPUは命令作成と送信の合計。GPU区間は判定開始から描画終了までの時間で、全件描画は描画パスのみ。
    GPU時間と本数は経路全体から別途{min(meta['frames'],256)}枚を抽出して計測しました。
    完了待ちはGPU処理と重なります。長い待ちも除外せず、最長値だけはmsで示します。</p>
    <p>静止画の比較では切り替え時のちらつきや、視点移動中の見え方の全ては評価できません。</p>
    <a href="trials.csv">試行別CSV</a>　<a href="quality.json">画質</a>　<a href="summary.json">集計</a>　
    <a href="A/run.json">Nativeのフレーム</a>　<a href="C/run.json">Chromeのフレーム</a>　
    <small>Git {escape(meta['commit'][:10])}</small>
    <script>
    const data={json.dumps(quality)}, $=id=>document.getElementById(id);
    function slide(){{
      const x=$('split').value;
      $('left').style.clipPath='inset(0 '+(100-x)+'% 0 0)';
      $('divider').style.left=x+'%';
    }}
    function show(){{
      const m=$('mode').value,t=$('tick').value,view=$('compare').value,split=view==='split';
      const path=i=>'quality/'+m+'/'+i+'-'+t+'.png';
      $('right').src=path(split?'2':view);
      $('left').src=path('1');
      for(const id of ['left','divider','split']) $(id).hidden=!split;
      $('high').href=path('1'); $('low').href=path('2'); $('diff').href=path('diff');
      const q=data[t][m+'_lod'];
      $('stats').textContent='LOD比較　SSIM '+q.ssim.toFixed(6)+'　RMSE '+q.rmse.toFixed(3)+'　差分率 '+data[t][m+'_changed_pct'].toFixed(3)+'%　視野内 '+data[t][m+'_visible']+' 本';
      slide();
    }}
    for(const id of ['tick','mode','compare']) $(id).onchange=show;
    $('split').oninput=slide; show();
    </script></html>"""
    (base/"report.html").write_text(html,encoding="utf8")


if __name__=="__main__":
    render(Path(sys.argv[1]))
