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

プレビューは画面更新のたびにカメラが1 tick進みます。画面表示の速度はベンチマークに使いません。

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

## 実験条件

| 項目 | 設定 |
| --- | --- |
| シーン | S1、10 × 10 の立方体、100 draw、各36 index、合計1,200三角形 |
| 描画 | 1280 × 720、BGRA8Unorm、Depth24Plus、MSAAなし、共通WGSL |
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
