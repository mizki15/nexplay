# NEXPLAY

WindowsのネイティブアプリとChromeのWebGPUで、同じ3Dシーンを描画して比較する実験環境です。計画書のA（Rust + wgpu / DX12）とC（RustをWasmにコンパイル + WebGPU）を実装しています。B（Wasmtimeでゲームロジックを実行する版）は今後の対象です。

## このPCで試す

PowerShellでプロジェクトのルートに移動します。ビルド済みなら、次のコマンドで短い動作確認ができます。

```powershell
python scripts/compare.py --quick
```

画面に出た `results/<日時>/report.html` を開くと、両版の速度、完了待ち時間、同じ時点の画像を比較できます。標準の5回計測には次を使います。計測前にプレビューを終了し、他のGPU負荷を抑えてください。

```powershell
python scripts/compare.py
```

### 動くシーンを見る

- ネイティブ版は `.\target\release\nexplay.exe` を起動します。ウィンドウを閉じると終了します。
- ブラウザ版は下のコマンドを実行して [localhost](http://127.0.0.1:8000/) をChromeで開きます。サーバーは Ctrl+C で停止します。

```powershell
python -m http.server 8000 --bind 127.0.0.1 --directory web
```

プレビューは画面更新のたびにカメラが1 tick進みます。Chromeでは下部から720p、1080p、4Kを選択し、キャンバスをダブルクリックすると全画面になります。ネイティブ版は以下で描画解像度を変えられます。

```powershell
$env:NEXPLAY_HEIGHT = "1080"  # 720 / 1080 / 2160
.\target\release\nexplay.exe --full-size
```

`--full-size` は枠なしの等倍ウィンドウです。画面に収まる解像度を選び、Escで閉じます。省略すると1280 × 720に縮小して表示します。ブラウザでは画面サイズに応じて拡大縮小されます。

## 画面表示を含む測定（M2）

```powershell
python scripts/display.py
python scripts/display.py --height 1080 2160 --quick
python scripts/display.py --mode C --height 720 2160  # Chromeのみ再測定
```

通常は720p、1080p、2160pの各条件でネイティブ版とChrome版を1回ずつ測ります。各20秒準備、60秒計測で計約8分です。短縮版は各1秒準備、3秒計測です。ウィンドウが順に開くので、同一モニターで画面を隠さず、操作せずに待ってください。フォーカスが外れた試行は無効と記録します。再試行は別のフォルダーに残ります。

- 3Dの色・深度ターゲットは指定の実解像度です。共通の全画面パスで1280 × 720へ転送します。出力先は同じサイズなので、4Kモニターへの等倍出力の負荷は含みません。
- ネイティブ版はFIFO、Chrome版は表示中の専用アプリウィンドウでrequestAnimationFrameを使います。共通の60 Hzカメラを経過時間で進め、表示更新のたびに描きます。遅れで表示できなかったカメラ位置をskipped_ticksに記録します。
- FPSは表示処理から戻った時刻の間隔数をその合計秒数で割った値です。P95とP99は各間隔の小さい順に95%、99%に達する値です。OSによる合成やモニターの走査は別途計測が必要です。

## 約10倍の差を検証する（M1の追加実験）

```powershell
python scripts/diagnose.py
python scripts/diagnose.py --height 2160 --quick
```

既定の720pで前回の条件を再現します。各版の開始時に20秒準備し、条件の順序を巡ごとに入れ替えて各2,000フレームを5回測定します。各条件の先頭で1組分を計測対象から除きます。短縮版は128フレーム、1回です。M1のChromeはヘッドレスです。

| 条件 | 変えるもの |
| --- | --- |
| sync2 | 基準。2枚ごとにmap_asyncの完了を待つ |
| sync32 | 32枚ごとと末尾で完了を待つ。1枚ごとのsubmit、2枚ごとの1画素コピーは維持 |
| empty2 | 描画パスとカメラ更新を省き、コマンド送信・コピー・2枚ごとの待ちを残す |
| gpu2 / gpu32 | 対応機で同じレンダーパスの開始・終了をGPU timestampで取得 |

GPUクエリは各フレームで結果を別領域に保存し、試行終了後にまとめて読みます。ブラウザが時刻を丸めるため、ゼロを含む全フレームの平均を取ります。全件ゼロなら欠測扱いです。GPU時間はCPU側の完了待ちと重なるので、単純に差し引いて通信時間を推定することはできません。クエリ自体の負荷を避けるため、速度の比較にはsync2、sync32を使います。

M2と追加実験はそれぞれ `results/display-日時`、`results/diagnose-日時` の `report.html` に集計します。元データは各条件のrun.jsonとframes.csvに残ります。

## 新しいPCでの準備と再ビルド

Windows x64、DX12対応GPU、WebGPUを利用できるChrome、Python 3.12、Rust stable、PowerShellを使います。開発時はRust 1.101.0のWindows GNU版で確認しました。GNU版はこのリポジトリの設定でrust-lldを使用します。Rustを通常の方法で導入済みなら、次を実行します。

```powershell
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.105 --locked
python -m pip install -r requirements.txt
.\scripts\build.ps1
```

この作業フォルダーでは `.tools` 内のRustとwasm-bindgenをビルドスクリプトが自動検出します。ソースを変更したら計測前に必ず `.\scripts\build.ps1` で両版を作り直してください。計測スクリプトは既存のバイナリを使います。

Chromeの場所が違う場合は `--chrome "C:\path\to\chrome.exe"` を指定します。比較時は専用プロファイル `.tools/chrome-test` と一時的なループバックHTTPサーバーを使います。同じ作業フォルダーでの同時計測は避けてください。

## 画像比較とオフスクリーン測定（M1）

`python scripts/compare.py --height 2160` のように指定します。1080pは1080、既定は720です。

| 項目 | 設定 |
| --- | --- |
| シーン | S1、10 × 10 の立方体、100 draw、各36 index、合計1,200三角形 |
| 描画 | 720p / 1080p / 2160p、BGRA8Unorm、Depth24Plus、MSAAなし、共通WGSL |
| カメラ | 同じtickから位置を計算。3,600 tickで1周 |
| M1 | オフスクリーンで20秒準備運転後、2,000フレームを5回ずつ計測。各試行の上限180秒 |
| 順序 | seed 20261227で各巡のA/C順を決定。試行の後に3秒待機 |
| 短縮モード | 250 ms準備運転、100フレームを各1回 |
| 画像 | tick 0、600、1800。RGB RMSE ≤ 3（8 bit）、輝度SSIM ≥ 0.99（8 × 8 非重複ブロック）。単色画像も失敗扱い |

1フレームに1回submitし、2フレームごとに最後の描画先から1画素をバッファにコピーします。map_asyncの完了を待って次の組に進みます。最終組の待ちを含めた経過秒でフレーム数を割り、試行ごとのfpsを算出します。A/Cはそれぞれの中央値の比です。

ブラウザではGPU処理に加え、プロセス間通信や完了通知の遅れが待ち時間に含まれます。短い処理はブラウザのタイマー精度によって0 msになる場合があります。GPU timestampは対応有無だけを記録します。ChromeのGPU情報は別途同じ電力設定で問い合わせた参考値で、実際に使用した物理GPUや内部バックエンドの特定には限界があります。温度やクロックの安定は自動判定していません。

## 結果と検証

- `environment.json` にCPU、GPU、OS、電源設定、コミット、バイナリとシェーダーのハッシュを保存します。
- `summary.json` と `report.html` に集計を保存します。レポートの画像とCSVは相対リンクなので、共有時にはフォルダー構成を維持してください。Chromeのログは共有前に内容を確認してください。
- `<巡>/A` と `<巡>/C` に各版の画像、計測値、フレーム別CSVを保存します。CSVの待ち時間は2枚分を偶数枚目に記録します。描画命令の作成時間にはカメラ更新を含みます。
- `<巡>/quality.json` と差分PNGで画質を確認できます。閾値を外れたら処理を止め、その巡のデータを残します。画質判定とは別に、画像を開いてオブジェクトの欠落も確認してください。

```powershell
python -m unittest discover -s scripts
cargo fmt --all -- --check
cargo clippy --release --workspace --all-targets --locked -- -D warnings
cargo test --release --locked --test gpu -- --ignored
```

ローカルのRustを使う場合は同じPowerShellで先に `. .\scripts\build.ps1` を実行してください。
