# NEXPLAY SDK とローカル配信

Windows 版で外部の Rust コードを Wasm にコンパイルし、署名済みの素材を描画・再生する手順です。ゲームの実装は不要です。

複数の GLB と音声を含む schema 3 は [統合 CLI とストリーミング](STREAMING.md) を参照してください。以下のサンプルは schema 2 の検証用です。

## ランチャーから取得・更新を試す

Rust の wasm32-unknown-unknown ターゲット、Python 3.12、OpenSSL 3、.NET 10 SDK と既存のビルド環境を使用します。リポジトリ直下で実行します。

```powershell
./scripts/build.ps1
python examples/media/demo.py
```

1. デモは一時フォルダーに2版のパッケージ、署名鍵、テスト用 CA とサーバー証明書を作り、ローカル HTTPS 配信を開始します。このデモ専用のライブラリに配信先を登録し、ランチャーを開きます。通常のライブラリと OS の証明書ストアは変更しません。
2. ランチャーで `127.0.0.1` の「取得して起動」を選びます。初回は青緑の立体が表示され、短いノイズ音が1回鳴ります。
3. 表示ウィンドウだけを閉じ、元の端末で Enter を押します。サーバーの公開版が 1.0.0 から 1.1.0 に切り替わります。
4. ランチャーで「更新を確認」を押して再度起動します。変更された素材はオレンジの PNG だけです。「v1.0.0 に戻す」で前版を復元できます。
5. 表示ウィンドウとランチャーを閉じるとサーバーが停止し、一時データが削除されます。

## SDK の使い方

[サンプルのエントリーポイント](../examples/media/guest.rs) はメッシュ、カメラ、音声の各命令を1回ずつ発行します。[素材生成コード](../examples/media/prepare.py) は UV 付き三角形メッシュ、検査用ストライプ、0.1秒の試験音を生成します。ファイルを残して確認するには、未使用の出力先で次を実行します。

```powershell
python examples/media/prepare.py target/probe-source --revision 1
python sdk/build.py examples/media --assets target/probe-source --out target/probe-v1
./target/release/nexplay.exe validate target/probe-v1/manifest.json
./target/release/nexplay.exe run --manifest target/probe-v1/manifest.json --dev
```

`sdk/build.py` は guest.rs、project.json、scene.json と宣言済みの素材を使います。すべて同じフォルダーにあれば `--assets` は省略できます。256 KiB を超えるファイルには既定で署名対象の分割ハッシュを生成します。`--whole-files` でファイル単位にできます。ビルドするのは自身が信頼する Rust ソースに限ってください。

### プロジェクト定義

```json
{
  "game_id": "org.nexplay.media",
  "game_version": "1.0.0",
  "title": "NEXPLAY Media Probe",
  "assets": ["model.obj", "texture.png", "sound.wav"]
}
```

scene.json の最小例は `{"materials":[[1,1,1]]}` です。RGB パレットをテクスチャに乗算します。assets を省略すると従来の schema 1、素材を指定すると schema 2 の media_v1 になります。ゲスト ABI はどちらも v1 です。素材の読み込みと検証は Windows ホストで行い、Wasm にファイルやネットワークのアクセス権限は渡しません。

| 素材 | 仕様 |
| --- | --- |
| model.obj | 8 MiB 以下の UTF-8。v、vt、正の1始まりの f v/vt による三角形。o、g、s は読み飛ばします。法線はフラグメントで計算します。頂点と UV 各10万件、三角形10万枚まで |
| texture.png | 8 MiB 以下、最大2048×2048、8ビット RGB または RGBA。アルファ0.5未満の画素は破棄します |
| sound.wav | 2 MiB 以下、最大10秒、8〜48 kHz、モノラルまたはステレオ、PCM16。fmt と data だけを持つ標準44バイトヘッダー |

OBJ と PNG は対で指定します。モデルなしの音声だけのパッケージは内蔵立方体を使います。schema 2 では1パッケージにつき各素材は1個です。モデルの描画は全インスタンス合計で最大120万三角形、エンティティ数は最大10万です。schema 2 では複数メッシュ、外部 MTL、スキニング、音声ストリーミングには未対応です。

### Rust インターフェース

[abi.rs](abi.rs) をルートの `abi` モジュールに置き、`export_nxp!(frame);` を記述します。マクロがホストとのバッファと必須のエクスポートを提供します。tick の開始時にコマンドバッファは空になります。

| 呼び出し | 用途 |
| --- | --- |
| `input.buttons()`、`input.movement()`、`input.dt()` | 入力ビット、移動軸、固定時間刻み |
| `out.model(id, Some(1), xyz, scale, xyzw)` | メッシュ1をパレット1で作成。更新は第2引数を None にします |
| `out.cube(id, Some(1), xyz, scale)` | 同じメッシュを単位回転で配置。従来のパッケージでは立方体になります |
| `out.camera(xyz, xyzw)`、`out.despawn(id)` | カメラ指定、エンティティ削除 |
| `out.play_sound()` | 素材ID 1を再生。1 tick 1命令まで。再生中の追加要求は無視します |

音声はウィンドウ表示時のみ Windows の再生 API に渡します。更新候補の試験実行、`--ticks`、静止画取得では命令を検証して音声は再生しません。音声デバイスが使用できない場合はログに記録して描画を続けます。

## 配信サーバーを個別に起動する

[鍵の準備](../RUNTIME.md#配信者の手順) を参照してください。以下では署名鍵の保管先を `$keys`、別に用意した TLS 証明書と秘密鍵のパスを `$cert` と `$tlsKey` に設定済みとします。TLS 証明書は IP アドレス 127.0.0.1 を SAN に含めてください。

```powershell
$repo = "$PWD/target/probe-releases"
$pub = "$keys/publisher.der"
openssl pkeyutl -sign -rawin -inkey "$keys/signing.pem" -in target/probe-v1/manifest.json -out target/probe-v1/manifest.sig
python server/nxp.py --root $repo --key $pub publish target/probe-v1
python server/nxp.py --root $repo --key $pub serve --cert $cert --tls-key $tlsKey --port 8443
```

ランチャーの「配信元を追加」で `https://127.0.0.1:8443/manifest.json`、独立に確認した公開鍵 DER、必要に応じて専用 CA の PEM を登録します。次版はバージョンを上げて別フォルダーで作成し、署名して同じリポジトリに publish します。サーバーの再起動は不要です。

- サーバーは1リポジトリにつき1配信先、1公開鍵を扱います。署名用の秘密鍵は配信に不要です。公開処理はローカル CLI に限定しています。
- publish は署名、サイズ、SHA-256、分割ハッシュを照合してから current を置き換えます。失敗時は前の公開先を維持します。素材の形式や命令自体の検証はランタイムも実施します。
- サーバーは署名済みの配布ファイルと、それらから再構成した分割データをメモリから返します。リポジトリ全体の静的配信は行いません。取得途中に公開版が変わって署名やハッシュが一致しなければ、更新を中止して再試行できます。
- 検証用のループバック HTTPS サーバーです。公開インターネットへの展開、認証付きの配布、CDN、常駐サービス登録は含みません。

## 再現テスト

`python tests/media.py -v` は実際の Windows デスクトップでランチャーを操作します。初回取得、更新時の HTTP リクエスト、更新前後の DX12 出力、復元後の画像一致、破損した素材の拒否を確認します。テスト用の短い音が鳴ります。
