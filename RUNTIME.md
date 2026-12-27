# NEXPLAY 開発版パッケージガイド

## 実行範囲

Windows版ホストがWasmtimeでゲームロジックを実行し、受け取った命令を検証してwgpuで描画します。現在の描画プロファイル `builtin_cube_v1` は単位立方体とRGBパレットを使います。任意のシェーダー、外部モデル、PBRには未対応です。

**配信者の公開鍵は、パッケージとは独立した信頼できる経路で入手してください。** HTTPS配信には `--key` を指定します。`--dev` は署名を検証しないため、自作のローカルファイルや自分で起動したループバックサーバーだけに使ってください。

## 作成と起動

[Waveのソース](examples/benchmark/guest.rs) と [Rust用の命令ライター](sdk/abi.rs) が最小構成の例です。`./scripts/build-package.ps1` はホストとWasmをビルドし、次の作成と検証を行います。手動実行する場合は未使用の出力先を指定してください。

```powershell
$nx = "./target/release/nexplay.exe"
& $nx pack target/wave-source --out target/wave
& $nx validate target/wave/manifest.json
& $nx run --manifest target/wave/manifest.json --dev
```

- 入力フォルダーには [project.json](examples/benchmark/project.json)、[scene.json](examples/benchmark/scene.json)、game.wasm を置きます。game_id は小文字英数字とハイフンで構成した名前をドットで区切り、game_version はSemVerで指定します。
- pack は配布用の2ファイルと、サイズ、SHA-256、実行条件を記録した manifest.json を生成します。シーンとマニフェストの上限は各256 KiB、Wasmは16 MiBです。パレットは1〜256色、各成分は0〜1です。
- validate は形式、整合性、Wasmのコンパイルと必須エクスポートの型を検証します。署名確認は行いません。ゲストコードの実行は run の段階で始まります。エラーが発生した場合は非ゼロで終了します。

## HTTPSで署名済みパッケージを配信する

### 配信者の手順

OpenSSL 3でEd25519鍵を準備します。初回のみ、リポジトリや公開ディレクトリの外に新しい鍵保管用フォルダーを作成します。既存の鍵がある場合は生成を省略してください。秘密鍵は暗号化し、パスフレーズを安全に管理します。

```powershell
$keys = Join-Path $HOME "nexplay-publisher"
New-Item -ItemType Directory -Path $keys -ErrorAction Stop
openssl genpkey -algorithm ED25519 -aes-256-cbc -out "$keys/signing.pem"
openssl pkey -in "$keys/signing.pem" -pubout -outform DER -out "$keys/publisher.der"
Get-FileHash "$keys/publisher.der" -Algorithm SHA256
```

pack の後に署名します。秘密鍵は配信サーバーにも渡しません。

```powershell
openssl pkeyutl -sign -rawin -inkey "$keys/signing.pem" -in target/wave/manifest.json -out target/wave/manifest.sig
openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$keys/publisher.der" -in target/wave/manifest.json -sigfile target/wave/manifest.sig
```

検証が成功した場合だけ、manifest.json、manifest.sig、game.wasm、scene.json の4ファイルを同一のHTTPSディレクトリに配置します。署名対象はmanifest.jsonのバイト列そのものです。再整形や改行変換は避け、更新時はファイルを再パッケージ化して署名し直してください。

### 利用者の手順

事前に確認した公開鍵を指定します。以下のURLと鍵パスは例です。公開鍵のSHA-256は配信者から別経路で受け取った値と照合してください。

```powershell
$nx = "./target/release/nexplay.exe"
$url = "https://downloads.example.org/wave/manifest.json"
$key = "$HOME/nexplay-publisher/publisher.der"
Get-FileHash $key -Algorithm SHA256
& $nx run --url $url --key $key --ticks 2000
& $nx run --url $url --key $key
```

オフラインでは起動ログの manifest_sha256 を指定します。キャッシュ内の署名と各ファイルのハッシュを再検証します。

```powershell
$hash = Read-Host "manifest_sha256"
& $nx run --cached $hash --key $key
```

HTTPSでは証明書とホスト名を確認し、リダイレクト、プロキシ、URL内の認証情報・クエリ・フラグメント、圧縮転送を使いません。プライベートCAは `--key $key --ca path/to/ca.pem` の順に指定します。指定時はそのCAだけを信頼します。接続は5秒、各リクエストは20秒で打ち切ります。署名が確認できるまでWasmとシーンを取得しません。自動で開発モードに切り替わることもありません。

### Windows版の隔離と制約

- Wasmの解析、コンパイル、初期化、tickは別プロセスで行います。親はサイズ制限のあるパイプで通信し、描画命令を検証してから状態に反映します。配信、キャッシュ、GPUは親が管理します。
- 子はWindowsの低整合性レベルに下げてトークンの特権を無効化します。Job Objectで同時1プロセス、プロセスメモリ512 MiBに制限し、親の終了時に子を終了します。制限を設定できない場合は起動を中止します。コンパイル応答の期限は15秒、初期化と各tickは2秒です。
- WasmにWASIやファイル、ネットワーク用のインポートは提供しません。低整合性レベルとJob Objectだけでは、ランタイム自体が侵害された場合の読み取りや通信をOSレベルで全面的に遮断できません。AppContainerは未使用です。
- `[signed]` は指定鍵で署名を確認したことを示します。その鍵で署名された他の作品や旧版も受理します。鍵の失効確認、ロールバック防止、配信元ごとの鍵の自動管理は未実装です。

## 開発用HTTP配信とオフライン起動

別のターミナルで配布フォルダーだけを公開します。

```powershell
python -m http.server 8000 --bind 127.0.0.1 --directory target/wave
```

```powershell
$nx = "./target/release/nexplay.exe"
$url = "http://127.0.0.1:8000/manifest.json"
& $nx run --url $url --dev --ticks 2000
& $nx run --url $url --dev --ticks 2000
$key = (Get-FileHash target/wave/manifest.json -Algorithm SHA256).Hash.ToLowerInvariant()
& $nx run --cached $key --dev
```

毎回マニフェストを取得し、キャッシュ内の各ファイルのサイズとハッシュを照合します。空のキャッシュから始めると初回は `cache_hits=0/2`、変更がなければ次回は `2/2` です。最後のコマンドはサーバーを停止しても実行できます。キーには起動時に表示される `manifest_sha256` も使えます。オフラインで破損を検出すると起動を中止します。

保存先は `%LOCALAPPDATA%/NEXPLAY/cache-v1` です。環境変数 `NEXPLAY_CACHE` で変更できます。自動削除はありません。配信は明示的にポートを指定した127.0.0.1の静的HTTPに限定し、Content-Lengthを必須とします。リダイレクトや圧縮には対応していません。

## ゲストABI v1

Wasm32リトルエンディアン、非共有メモリ1個、最大値の宣言が必須で上限は64 MiBです。インポート、WASI、startセクションは使用できません。初期化と各tickにそれぞれ200万単位のWasmtime fuelを割り当てます。これは実時間の上限ではありません。

| エクスポート | 役割 |
| --- | --- |
| memory | ゲストの線形メモリ |
| abi_version() | 1を返す |
| init(seed_lo, seed_hi) | 現在は両方0。成功時0 |
| input_ptr(), output_ptr() | 4バイト境界の非重複バッファ。tick中の移動は禁止 |
| output_len() | ヘッダーを含む出力バイト数 |
| tick(tick_id) | 0から開始。成功時0 |

すべての関数の引数と戻り値はi32です。表示時は固定60 Hzで更新し、長い停止後の経過時間は1フレームあたり最大100 msに制限します。入力32バイトの先頭はu32のボタンです。下位ビットからW、S、D、A、E、Q、右、左、上、下、左Shift、右Shift、Spaceの順です。オフセット12、16、20にf32でD−A、W−S、1/60を渡します。残りは0です。

出力の先頭8バイトはu32の命令数と予約値0です。後続は1命令64バイトで、上限は1回4,096命令、同時に10万エンティティです。検証に失敗したtickは全体を破棄します。

| 32ビット単位の位置 | 内容 |
| --- | --- |
| 0〜3 | 操作、ID、メッシュ、予約値0 |
| 4〜6 | 位置XYZ、f32 |
| 7〜9 | スケールXYZ、f32 |
| 10〜13 | 単位クォータニオンXYZW、f32 |
| 14〜15 | マテリアル、予約値0 |

操作1は新規作成で、非ゼロのID、メッシュ1、1始まりの色番号を指定します。操作2は既存IDの姿勢とスケールを更新し、メッシュと色番号を0にします。操作3は削除で、IDより後ろはすべて0です。操作4はカメラのワールド姿勢を設定し、ID、メッシュ、スケール、色番号を0にします。

## 再現テスト

標準の target/wave を作成してから実行します。

```powershell
cargo test --release --locked -- --include-ignored
python tests/package.py
python tests/secure.py
node tests/wave.mjs target/wave/game.wasm
./target/release/nexplay.exe run --manifest target/wave/manifest.json --dev --ticks 2000 --capture target/final.bgra
```

Rust直接実行、Wasmtime、Node.jsのV8で、無入力2,000 tick分の出力バイト列を順にSHA-256へ渡し、[共通の期待値](tests/wave.sha256) と照合します。ブラウザ描画の比較は含みません。Pythonテストは改変、キャッシュ再利用、部分再取得、オフライン起動も確認します。

`--ticks` の elapsed_ms はゲストの呼び出し、プロセス間通信、メモリ転送、ホストの検証・状態更新、ハッシュ計算を含みます。コンパイル、初期化、GPU描画は含みません。`--capture` は最後の状態を1回だけ描画して新規ファイルに保存します。形式は既定で1280×720のBGRA8です。環境変数 `NEXPLAY_HEIGHT` に1080または2160も指定できます。

Windowsでの tests/secure.py にはOpenSSL 3とPythonが必要です。テストごとに一時鍵とローカルHTTPSサーバーを作成し、証明書、署名、改ざん、実行予算、低整合性レベル、親子の異常終了を検証します。OSの信頼ストアは変更しません。
