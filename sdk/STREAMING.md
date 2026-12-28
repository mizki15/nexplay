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
- ワーカーは次の取得を始めるときに、保留中の音声、カメラに近いモデルの順に選びます。同じモデルを複数箇所で使う場合は最短距離を使い、同距離なら小さい ID が先です。画面外でもエンティティから参照されていれば対象です。読み出し中の1件は中断しません。転送中に次の1件を取得・検証・デコードできます。
- 検証済みの頂点と RGBA を頂点単位、行単位で分割し、転送完了後に差し替えます。参照が消えた転送は破棄します。解放した素材も再参照時にディスクまたは配信元から取得し、再検証します。
- 登録ライブラリの新規版は全素材の検証が通るまで切り替えません。オフライン復元時も追加ファイルのハッシュを確認します。直接 URL から起動した場合は初回表示後も読み込みを続け、失敗時はセッションを停止します。

### GPU 転送と解放

通常のパッケージ表示で使うホスト側の設定です。起動前に環境変数で変更できます。

| 設定 | 既定値 | 範囲と意味 |
| --- | ---: | --- |
| NEXPLAY_ADAPTIVE | 自動 | 1 で適応型、0 で固定。未指定時は NEXPLAY_UPLOAD_KIB に数値が指定されていれば従来どおり固定、それ以外は適応型 |
| NEXPLAY_UPLOAD_KIB | 適応型 5120、固定 2048 | 64〜65536 KiB。描画更新1回で送る追加 GLB のデータ量の上限 |
| NEXPLAY_VRAM_MIB | 128 | 1〜1024 MiB。転送中を含む追加 GLB の総容量 |
| NEXPLAY_IDLE_FRAMES | 30 | 0〜3600 回。最後の参照後にモデルや音声を保持する描画更新回数 |

容量には RGBA、頂点、インスタンス用バッファを含みます。起動素材、画面用バッファ、一時領域、アロケーターの余白は別に確保されるため、プロセス全体の VRAM 使用量は設定を超えることがあります。容量が不足すると未使用期間の長い素材から解放します。参照中のモデルだけでも収まらないときは優先順に収まるものを選び、残りは代替表示を続けます。再生中の音声データは再生終了まで保持します。

検証用の `--ticks` と `NEXPLAY_EAGER=1` は全件読み込みを維持します。通常の `--profile 新規ファイル.json` では、最初の表示対象が予算内で揃った時刻を ready_ms に記録します。stream の各行は順に転送バイト数、確保中の素材バイト数、表示可能なモデルのビットマスク、予算超過で除外した件数、要求モデルのビットマスクです。ビット位置はモデル ID に対応します。local_usage_budget は DXGI が利用できる場合の使用量と予算です。NEXPLAY_PROFILE_MS で記録の最低時間を起動からのミリ秒単位で指定できます。

### 適応型ストリーミング

通常は上限2 MiBで開始します。成功した画面表示の間隔のうち、2〜50 msに入る直近24件から下位25%付近の値を基準にします。3件集まるまでは16.67 msを仮の基準とします。適応型では環境変数 `NEXPLAY_FEEDBACK` で制御方式を選べます。

| 値 | 測定と制御 |
| --- | --- |
| cost（既定） | 描画と転送について、CPU と GPU の負荷を別々に測り、余裕の少ない側に合わせる |
| observe | cost と同じ転送経路と計測を使い、表示間隔だけで制御する |
| present | 従来の転送経路を使い、表示間隔だけで制御する |

**cost の制御**　CPU と GPU ごとに基準時間の75%から描画時間を引き、基準の4〜28%の範囲に収めた時間を転送に割り当てます。転送枠を超えた場合や、描画だけで基準の72%を超えた場合は上限を半減します。両方の処理系で各しきい値の75%未満に収まり、現在の上限の半分以上を送った場合は1 MiB増やします。下限は512 KiBです。転送量がゼロのサンプルでは上限を変更しません。

GPU の時刻は4個の読み戻しバッファを使って非同期に取得します。4フレームより古い値や、前に使った測定値よりも古い値は制御に使いません。GPU がコピー命令の時刻測定に対応しない場合や新しい測定値が届かない場合は、表示間隔で制御します。

**表示間隔による制御**　3件以上の有効な表示間隔が集まると、転送したフレームの間隔に応じて次の上限を決めます。

- 基準を25%より大きく上回ると半減します。下限は512 KiBです。
- 基準の112%以内かつ2 ms以上の間隔が転送中に2回続くと1 MiB増やします。転送のない更新では連続回数をリセットします。
- 指定した上限が開始値や下限より小さい場合は指定値を優先します。VRAM 予算や解放の条件は変わりません。

画面表示の間隔には CPU 処理や同期待ちも含まれます。どの方式でも1件ずつ転送するため、残量が少ない場合や次の素材が届いていない場合は上限まで使いません。

たとえば適応型の上限を4 MiBにするには、起動前に次のように設定します。

```powershell
$env:NEXPLAY_ADAPTIVE = "1"
$env:NEXPLAY_UPLOAD_KIB = "4096"
```

同じ設定で NEXPLAY_ADAPTIVE を 0 に変更すると4 MiB固定になります。`--profile` の upload_limits は各表示に使った上限をバイト単位で記録します。同じ位置の stream の先頭要素が実際の転送量です。

cost と observe で GPU 計測が有効な場合、cost_ms に次の順で記録します。

| 列（0始まり） | 内容 |
| --- | --- |
| 0、1 | 元のフレーム番号、転送バイト数 |
| 2、3 | CPU の描画準備と命令記録、転送用バッファ準備とコピー命令記録（ms） |
| 4、5 | GPU のシーン描画パス、頂点とテクスチャのコピー（ms） |
| 6 | 結果を受け取ったフレーム番号 |

CPU は描画スレッドでの経過時間です。ファイル取得、デコード、モデル作成、キュー送信、表示待ちは含みません。GPU の描画時間には最終画面への転写を含みません。行番号とフレーム番号は一致しないことがあります。未取得のサンプルは省くため、stream と対応させるときは列0を使ってください。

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
