# NEXPLAY 開発版パッケージガイド

## 実行範囲

Windows版ホストがWasmtimeでゲストを実行し、命令を検証してwgpuで描画します。`builtin_cube_v1` は単位立方体とRGBパレットを使います。`media_v1` はOBJ、PNG、WAVを扱います。[SDKと配信サーバーのガイド](sdk/README.md) に対応形式と実行例があります。

**配信者の公開鍵は、パッケージとは独立した信頼できる経路で入手してください。** HTTPS配信には `--key` を指定します。`--dev` は署名を検証しないため、自作のローカルファイルや自分で起動したループバックサーバーだけに使ってください。

schema 3 の `stream_v1` は複数の静的 glTF メッシュと音声を非同期で読み込みます。[対応範囲、ID、ディスクキャッシュの管理方法](sdk/STREAMING.md) を参照してください。

## 作成と起動

[Waveのソース](examples/benchmark/guest.rs) と [Rust用の命令ライター](sdk/abi.rs) が最小構成の例です。`./scripts/build-package.ps1` はホストとWasmをビルドし、次の作成と検証を行います。手動実行する場合は未使用の出力先を指定してください。

```powershell
$nx = "./target/release/nexplay.exe"
& $nx pack target/wave-source --out target/wave
& $nx validate target/wave/manifest.json
& $nx run --manifest target/wave/manifest.json --dev
```

- 入力フォルダーには [project.json](examples/benchmark/project.json)、[scene.json](examples/benchmark/scene.json)、game.wasm を置きます。game_id は小文字英数字とハイフンで構成した名前をドットで区切り、game_version はSemVerで指定します。
- pack は必須の2ファイルと宣言した素材のほか、、サイズ、SHA-256、実行条件を記録した manifest.json を生成します。シーンとマニフェストの上限は各256 KiB、Wasmは16 MiBです。パレットは1〜256色、各成分は0〜1です。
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

検証が成功した場合だけ、manifest.json、manifest.sig、game.wasm、scene.json の4ファイルと宣言した素材を同一のHTTPSディレクトリに配置します。署名対象はmanifest.jsonのバイト列そのものです。再整形や改行変換は避け、更新時はファイルを再パッケージ化して署名し直してください。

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

### 公開鍵と起動リンクを登録する

Windowsでリリースビルド後に次を実行します。配信者の公開鍵は登録前に別経路で照合してください。URLは例です。

```powershell
./scripts/register-url.ps1
$nx = "./target/release/nexplay.exe"
& $nx keys add publisher.der https://downloads.example.org/wave/manifest.json
& $nx keys list
```

- 登録スクリプトは現在のユーザーの `%LOCALAPPDATA%\NEXPLAY\bin` に実行ファイルをコピーし、`HKCU\Software\Classes\nexplay` にハンドラーを登録します。更新後も同じスクリプトでコピーし直します。`./scripts/register-url.ps1 -Uninstall` でURL登録のみ解除できます。
- `keys add` は公開鍵、正規化したHTTPSマニフェストURL、任意の専用CAを組にして保存します。専用CAが必要なときは末尾に `--ca ca.pem` を追加します。鍵を更新する場合は新しい鍵で再登録してください。
- `keys list` は公開鍵のSHA-256、状態、配信先、起動リンクを表示します。出力された `nexplay://launch/<64桁の小文字16進ID>` をリンクとして使います。ブラウザによっては外部アプリを開く確認が表示されます。
- IDは登録内容のSHA-256です。専用URLには配信先や鍵のパス、追加のコマンド引数を指定できません。未登録のID、変更された登録内容、失効済みの鍵は配信先に接続する前に拒否します。起動ごとに署名とファイルを検証します。
- CLIから同じ登録内容を使って測定する場合は `nexplay.exe run --registered ID --ticks 2000` を使います。

## ライブラリと自動更新

### Windows ランチャー

.NET 10 SDK がある環境では `./scripts/build.ps1` が Windows ランチャーもビルドします。GUI だけを再ビルドする場合は `./scripts/build-launcher.ps1` を使います。実行には .NET 10 Desktop Runtime が必要です。ビルド後に `./scripts/register-url.ps1` を実行すると、ユーザー用フォルダーのランタイムとランチャーを更新できます。

```powershell
./target/release/nexplay.exe launcher
# インストール済みの GUI を直接開く場合
& "$env:LOCALAPPDATA\NEXPLAY\bin\Nexplay.Launcher.exe"
```

1. 「配信元を追加」で HTTPS マニフェスト URL と公開鍵 DER を指定します。専用 CA は必要な場合だけ指定します。別経路で確認した鍵の SHA-256 と一致する場合に登録します。
2. 「配信コンテンツ」から対象を選び「取得して起動」を押します。初回取得後はタイトル・バージョンで識別できます。「詳細」から起動リンクをコピーしたり、公開鍵を失効させたりできます。
3. 通常の「起動」および `nexplay://` からの起動では毎回更新を確認します。「更新を確認」は取得済みの有効な配信元を順番に更新します。「オフライン起動」はネットワークに接続せず、保存した署名と本体を再検証します。
4. 前の版がある場合は「v… に戻す」で復元できます。確認ダイアログを承認すると1世代前の版に戻ります。問題があった版は自動で再適用されません。修正版は過去に適用した最高バージョンを超える番号で配布してください。

CLI でも同じライブラリを使えます。ID は `keys list` の起動リンク末尾にある64桁の登録IDです。

```powershell
$nx = "./target/release/nexplay.exe"
& $nx library list
$id = Read-Host "登録ID"
& $nx library update $id
& $nx run --registered $id --ticks 2000
& $nx run --installed $id --ticks 2000
& $nx library rollback $id
```

### 更新の検証と復旧

登録ごとに同時更新をロックし、`%LOCALAPPDATA%\NEXPLAY\trust-v1\library` に現行版、前版、適用済みの最高バージョンを保存します。初回の署名済み game_id を固定します。同じマニフェストは再利用し、内容が異なる場合は SemVer の優先順位が上がるときだけ候補にします。ビルドメタデータだけの変更は更新として扱いません。

1. マニフェストの Ed25519 署名と鍵の失効状態を確認します。新規ファイルはサイズと SHA-256 を照合し、既存ファイルを上書きせずハッシュ別に保存します。
2. 新しい候補を AppContainer で初期化し、無入力で60 tick 分の描画命令を検証します。保存内容を署名から再検証し、新しいワーカーで再コンパイルできることを確認します。
3. 一時ファイルを同期してから登録単位の状態ファイルを置換します。検証失敗時は現行版を維持します。明示的な更新コマンドではエラーを返し、通常起動では検証済みのローカル版があれば起動を続けます。初回取得に失敗した場合や鍵の失効時には起動しません。
4. ローカル版を復元できない場合、前版が残っていればその署名・ファイルも再検証して復旧します。両方が壊れていると起動を中止します。60 tick より後の障害、特定の入力による障害、GPU 表示上の不具合は自動検出の対象外です。その場合は手動で前版に戻してください。

更新履歴の対象は登録したライブラリ項目です。任意の `run --url` や開発モードはライブラリを変更しません。バックグラウンド常駐やランチャー自体の自動更新は行いません。

### 差分配信

既存の配布形式では SHA-256 が異なるファイルだけを取得します。大きな Wasm の一部だけが変わる場合、配信者は次の形式で作成できます。

```powershell
& $nx pack target/wave-source --out target/wave-next --chunks
```

先に project.json の game_version を上げてください。256 KiB を超えるファイルは固定長のブロックに分割されます。署名するマニフェストに各ブロックの SHA-256 が順に入ります。通常の署名手順を行い、配布ファイルに加えて生成された `chunks/` ディレクトリも配信してください。分割データはマニフェストより先に配置します。

クライアントは保存済みブロックを再検証し、不足分だけを `chunks/<SHA-256>` から取得します。最後にファイル全体も照合します。挿入で境界がずれた場合は転送量が増えます。ログの `asset_bytes` はマニフェスト、署名、HTTP ヘッダーを除いた取得データ量です。

### 更新テスト

`python tests/updates.py` は一時鍵とローカル HTTPS サーバーで、署名不正、別作品、初回 tick の異常、ファイル欠落、失効、前版への復元、破損した分割データを検査します。テスト用の 524,880 バイトの Wasm の最終バイトのみを変更した場合、本体の取得は末尾の592バイトだけでした。実作品の平均値ではありません。

`python tests/launcher.py` は Windows デスクトップでランチャーを開き、検索、更新、オフライン起動と終了を確認します。対象はテスト用ライブラリです。

### 鍵を失効させる

```powershell
$fingerprint = Read-Host "keys list の key= に表示された公開鍵のSHA-256"
& $nx keys revoke $fingerprint
& $nx keys list
```

失効の対象は公開鍵のフィンガープリントです。リンクIDやマニフェストのハッシュとは異なります。同じ鍵の全登録、再登録、直接の `--key` 指定、署名付きキャッシュからの次回起動を拒否します。署名ファイルが残るキャッシュは `--dev` でも起動できません。失効の取り消しコマンドはありません。

登録内容と失効記録はユーザー単位で `%LOCALAPPDATA%\NEXPLAY\trust-v1` に保存します。実行中のセッションの強制停止、他端末への同期、配信者からの失効通知、同一ユーザーによる信頼ストアの削除への対策は含みません。開発者が明示的にローカルファイルを実行する `--dev` は署名管理の対象外です。

### Windows版の隔離と制約

- 親プロセスがHTTPS、キャッシュ、GPUを管理します。Wasmの解析、コンパイル、初期化、tickはネットワーク等の追加機能を付与しないAppContainer `Nexplay.Wasm.v1` で実行します。継承ハンドルは標準入出力とエラー用のパイプに限定します。親は描画命令を検証してから反映します。
- AppContainerトークンを確認し、Job Objectで同時1プロセス、プロセスメモリ512 MiBに制限します。親の終了時には子も終了します。設定に失敗した場合は起動を中止します。コンパイル応答の期限は15秒、初期化と各tickは2秒です。
- WasmにWASIやファイル、ネットワークのインポートは提供しません。WindowsがAppContainerに許可するシステム資源や専用領域は存在します。プロファイルはパッケージ間で共通です。
- `[signed]` は指定鍵で署名を確認したことを示します。署名済みの旧版や同じ鍵で署名された別作品への差し替えを検知する仕組みはありません。

### 隔離とURL起動の再現テスト

通常のWindowsユーザー環境で `./target/release/nexplay.exe sandbox-check` を実行します。外部へのTCP接続を試すためネットワークが必要です。Wasmを使わず、親と本番と同じ制限を適用した子で同一の操作を行います。ファイルの内容やアプリのデータは送信しません。

| 操作 | 親 | AppContainerでの実測 |
| --- | --- | --- |
| 一時ファイルを読み取り用に開く | 成功 | アクセス拒否 5 |
| 同じファイルを書き込み用に開く | 成功 | アクセス拒否 5 |
| 127.0.0.1のテスト用TCPリスナーに接続 | 成功 | 4秒でタイムアウト、受信なし |
| github.comのTCP 443にIPv4で接続 | 成功 | アクセス拒否 10013 |

タイムアウトは診断表示で -2 です。明示的なアクセス拒否とは区別します。親の操作が失敗した場合は検証不能としてエラーを返します。判定はこの一時ファイルと接続先に限ります。

`python tests/activation.py` はハンドラー登録後に実行します。テスト用の一時的な信頼ストアとローカルHTTPSサーバーを用意し、WindowsのShellExecuteExWを通して署名済みサンプルのウィンドウを開き、タイトル、取得ファイル、正常終了を確認します。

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

操作1は新規作成で、非ゼロのID、メッシュ1または宣言済みの追加メッシュID、1始まりの色番号を指定します。操作2は既存IDの姿勢とスケールを更新し、メッシュと色番号を0にします。操作3は削除で、IDより後ろはすべて0です。操作4はカメラのワールド姿勢を設定し、ID、メッシュ、スケール、色番号を0にします。操作5は音声再生で、宣言済みの音声IDを第2ワードに指定し、残りを0にします。音声IDが宣言されていない場合や同じtickでの多重指定は拒否します。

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

Windowsでの tests/secure.py にはOpenSSL 3とPythonが必要です。テストごとに一時鍵とローカルHTTPSサーバーを作成し、証明書、署名、改ざん、実行予算、公開鍵失効、不正リンク、低整合性レベル、親子の異常終了を検証します。OSの信頼ストアは変更しません。
