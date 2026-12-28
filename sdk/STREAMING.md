# 統合 CLI とストリーミング

リポジトリ直下で `python sdk/nxp.py --help` を実行します。Windows のリリースビルド、Python 3.12、Rust の wasm32-unknown-unknown ターゲット、署名・配信時には OpenSSL 3 が必要です。既存の Rust CLI と sdk/build.py も使えます。

## 最小構成

```powershell
python sdk/nxp.py init target/my-project
python sdk/nxp.py build target/my-project --out target/my-package
python sdk/nxp.py validate target/my-package/manifest.json
python sdk/nxp.py run --manifest target/my-package/manifest.json --dev
```

init は新しいフォルダーに guest.rs、abi.rs、project.json、scene.json を生成します。build は宣言したファイルをステージングして Wasm とマニフェストを作成します。信頼できるソースだけをビルドしてください。

## 複数アセット

追加素材を project.json の assets に指定すると、schema 3 の stream_v1 パッケージになります。起動に必要な Wasm、シーン定義、従来の素材は先に読み込みます。追加素材は startup が false となり、署名対象に含まれます。

```json
{
  "game_id": "local.inspection",
  "game_version": "1.0.0",
  "title": "Inspection",
  "assets": ["mesh-2.glb", "mesh-3.glb", "sound-2.wav"]
}
```

| ID | メッシュ | 音声 |
| --- | --- | --- |
| 1 | 従来の OBJ と PNG、または内蔵立方体 | 宣言した sound.wav |
| 2〜17 | mesh-2.glb 〜 mesh-17.glb | sound-2.wav 〜 sound-17.wav |

番号は種類ごとに独立し、連番である必要はありません。追加素材は合計192 MiB までです。最大16個の追加 GLB と16個の追加 WAV を宣言できます。音声は従来と同じ PCM16、各2 MiB 以下です。複数音声の同時ミキシングには対応していません。

```rust
if tick == 0 {
    out.spawn(1, 2, 1, [0.,0.,0.], [1.;3], [0.,0.,0.,1.]);
    out.sound(2);
}
```

spawn の先頭3引数はエンティティ ID、メッシュ ID、パレット ID です。作成したモデルの姿勢を更新するときは `out.model(1, None, ...)` を使います。未宣言の ID は拒否します。追加モデルがある場合は全体で最大24エンティティです。読み込み中はメッシュ1を代替表示し、準備できたものから順に差し替えます。まだ届いていない音声は直近の要求を1件だけ保留します。

### glTF の取り込み

```powershell
python sdk/nxp.py import source/model.gltf --out target/my-project/mesh-2.glb
```

- JSON 形式の glTF 2.0 は、1個のローカルバッファと PNG を含む自己完結 GLB に変換します。相対パスは glTF のフォルダー内に限定し、対応する Base64 データ URI も使用できます。ネットワーク上の素材や親ディレクトリの参照は拒否します。手元に対応する GLB があればそのまま配置できます。
- ビルド時と実行時に検証します。1ファイル16 MiB、1メッシュ、1プリミティブ、最大5万三角形です。位置、任意のインデックス、ベースカラー係数、任意の埋め込み PNG とその UV を読み込みます。PNG は最大2048×2048の RGB8 または RGBA8 です。
- メッシュのローカル座標を使います。シーン階層やノード変換は適用しないため、必要な変換を事前に焼き込んでください。スキン、アニメーション、モーフ、スパースアクセサ、必須拡張、外部テクスチャは対象外です。陰影は既存のシェーダーによる簡易表示です。
- バックグラウンドスレッドが順番に取得・ハッシュ検査・デコードを行います。完成した素材を待機させるキューは1件で、描画側は1フレームにつき最大1件を受け取ります。GPU 登録は描画側で行い、解放はセッション終了時です。1ファイル全体を検証してから反映し、個別モデル内の段階的な詳細化は行いません。
- 登録ライブラリの新規版は全素材の検証が通るまで切り替えません。オフライン復元時も追加ファイルのハッシュを確認します。直接 URL から起動した場合は初回表示後も読み込みを続け、失敗時はセッションを停止します。

### 12モデルの検証用パッケージ

```powershell
python examples/stream/prepare.py target/stream-src --edge 1536
python sdk/nxp.py build examples/stream --assets target/stream-src --out target/stream-dist
python sdk/nxp.py run --manifest target/stream-dist/manifest.json --dev
```

検証用データは新規ディレクトリに生成してください。小規模な確認では `--edge 128` を指定できます。[性能測定と結果](../benchmarks/README.md) には一括読み込みと比較するコマンドがあります。

## 署名と配信

[鍵と TLS 証明書の準備](README.md) を済ませます。以下の変数には実際のファイルを指定してください。sign はローカルで検証した後、秘密鍵を OpenSSL に渡して manifest.sig を新規作成します。公開鍵は DER 形式です。

```powershell
python sdk/nxp.py sign target/stream-dist --private-key $signingKey
python sdk/nxp.py publish target/stream-dist --root target/releases --key $publicKey
python sdk/nxp.py serve --root target/releases --key $publicKey --cert $cert --tls-key $tlsKey
```

別のターミナルで登録し、表示される ID を指定して起動します。

```powershell
python sdk/nxp.py keys add $publicKey https://127.0.0.1:8443/manifest.json --ca $ca
python sdk/nxp.py library list
python sdk/nxp.py run --registered $id
```

## ディスクキャッシュ

```powershell
python sdk/nxp.py cache stats
python sdk/nxp.py cache verify
python sdk/nxp.py cache prune --max-mib 512 --dry-run
python sdk/nxp.py cache prune --max-mib 512
```

stats は objects と chunks のファイル数、総容量、保護対象の容量をバイト単位で表示します。verify は両ディレクトリの SHA-256 と登録版のファイル欠落を検査します。破損時は配信サーバーを起動し、`python sdk/nxp.py library update $id` で再取得します。

prune は明示的に実行したときだけ容量を削減します。まず分割データ、次に未保護の本体を更新日時の古い順に削除します。ライブラリの現行版と復元用の前版に必要な本体は残すため、指定容量に届かない場合は target_met が false になります。ライブラリ未登録の直接 URL 取得分は削減対象です。削減後はオフラインで使えなくなる場合があります。実行中は共有ロックを取得し、競合する削減処理を拒否します。
