# KuniJiban ボーリング柱状図

国土地盤情報検索サイト「KuniJiban」のボーリング柱状図（BED XML、約20.3万本）を、
AI や DuckDB から扱いやすい [Portolan](https://github.com/portolan-sdi/portolan-spec) カタログに変換する。

## データソース

- [国土地盤情報検索サイト KuniJiban](https://www.kunijiban.pwri.go.jp/)
- 形式：BED XML（Ver 1.10 / 2.00 / 2.01 / 2.10 / 3.00 / 4.00）、1ボーリング1ファイル、Shift_JIS
- [利用規約](https://www.kunijiban.pwri.go.jp/jp/terms.html)：複製・頒布・販売まで許諾。第三者に提供する際は「国土地盤情報検索サイトの地盤情報である」ことを表示する。地盤情報に著作権を設定してはならない
- 手元の XML は `ver_1_10/` 〜 `ver_4_00/` に版ごとに置く（ファイル名は KuniJiban の ID、計約6.8GB）。
  差分は `list_records.py` と `fetch_xmls.py` で取得する
- **ID の振り直し**：KuniJiban は 2026年9〜10月に全件の ID を「旧 ID × 1000 ＋ ランダムな3桁」に変えた（旧 ID では XML を取れない）。
  手元の XML は 2026-12-04 に `rekey_xmls.py` で新しい ID の名前に変えた（元に戻すときは 新ID ÷ 1000 の切り捨て）

## 出力（Portolan カタログ）

```
data/kunijiban/catalog/
├── catalog.json, AGENTS.md, README.md
├── boreholes/            GeoParquet 2.0  地点と調査の情報（約20.3万本）。地図表示用の PMTiles とスタイルも置く
├── layers/               Parquet         地層区分（約164万層）
├── spt/                  Parquet         標準貫入試験・N値（約285万回）
├── water_levels/         Parquet         孔内水位（約46万回）
├── colors/               Parquet         色調の区間（約171万）
├── descriptions/         Parquet         観察記事の区間（約127万）
├── density_consistency/  Parquet         相対密度・相対稠度の区間（約46万）
└── samples/              Parquet         試料採取（約50万）
```

8つの表は `borehole_id` で結合する。技術者の氏名・資格の登録番号・電話番号は個人の情報なので取り出さない。
岩盤の区分・原位置試験・土質試験の結果はまだ取り出していない。座標の扱い：

- 旧日本測地系の点だけ TKY2JGD で JGD2000 に変換し、**地震による地殻変動の補正（PatchJGD）はかけない**
- XML に書かれた座標と測地系は `source_lon` / `source_lat` / `source_datum` に残す
- ジオメトリの CRS は JGD2011（EPSG:6668）として宣言する

## パイプライン

```
KuniJiban
    │
    ├─ list_records.py              → data/kunijiban/listing/<日付>/    検索 API の全ページ（今の ID・調査コード）と元データの状態
    └─ fetch_xmls.py                → <XMLのルート>/ver_*/<ID>.xml       一覧にあって手元にない柱状図 XML を取得
         │
BED XML（ver_*/）
    │
    ├─ borehole-db-maker（Rust）     → data/kunijiban/staging/*.parquet   9つの表（地点・調査情報・地層・N値・水位・色調・観察記事・相対密度稠度・試料採取）
    ├─ build.sql（DuckDB）           → 不明値の NULL 化、日付の解釈、メッシュコード、Hilbert 順の並べ替え
    ├─ DuckDB                        → boreholes を GeoParquet 2.0（GEOMETRY 型・bbox 列・3万行/row group）に
    └─ portolan-cli 0.8.0            → STAC メタデータ・README・サムネイルの生成と検証
         + catalog/（手書き）          AGENTS.md・metadata.yaml・列の説明・README の追記
```

## 実行方法

DuckDB・uv・Rust・PROJ・tippecanoe が必要（tippecanoe は地図表示用の PMTiles を作るのに使う）。PROJ は、XML のパーサ（boring-parser）が座標変換のために proj クレート経由でシステムの libproj を使う
（macOS なら `brew install proj`。`pkg-config --modversion proj` で確かめられる）。

旧日本測地系の変換パラメータ `params/TKY2JGD.par` はリポジトリに入れていない。
[国土地理院の TKY2JGD のページ](https://www.gsi.go.jp/sokuchikijun/tky2jgd_download.html)から入手して `kunijiban/params/` に置く。

```bash
# リポジトリのルートから
# 1. 今の一覧を取る（7,457ページ、約3時間。ページは保存されるので途中から再開できる）
python3 kunijiban/list_records.py
# 2. 一覧にあって手元にない XML を取る（1件あたり約1秒）
python3 kunijiban/fetch_xmls.py ~/playground/cesiumtiles-rs data/kunijiban/listing/<日付>
# 3. カタログを作る（約1分。初回は Rust のビルドにさらに1分ほどかかる）。KUNIJIBAN_LISTING を渡すと、その一覧の時点の元データの状態が公開時に freshness.json に入る
KUNIJIBAN_XML_DIR=~/playground/cesiumtiles-rs \
KUNIJIBAN_LISTING=data/kunijiban/listing/<日付> \
BASE_URL=https://portolan.groovyjovy.dev/kunijiban \
kunijiban/build.sh
```

KuniJiban から削除されたものは手元の XML に残ってしまうので、一覧と突き合わせて外す
（`rekey_xmls.py` の「旧一覧にあり今はない」の扱いと同じく `deleted_from_kunijiban/` に移す）。

`BASE_URL` は AGENTS.md / README.md のクエリ例に埋め込まれる。省略すると `.`（カタログ内の相対パス）になるので、公開用に作るときは必ず指定する。

## ファイル構成

- `src/`（borehole-db-maker）：BED XML → 9つの Parquet 表。XML は [boring-parser](https://crates.io/crates/boring-parser)（[boring-rs](https://github.com/groovyjovy/boring-rs)、`Cargo.toml` で 0.5.0 に固定）の版ごとの構造体で読む
  - `main.rs`：ファイルの読み込み（Shift_JIS）と並列処理、`bed.rs`：版ごとの要素の取り出しと表の行への分解、
    `labels.rs`：コード表（調査目的・対象、相対密度・稠度、試料採取方法）と値の読み方、`tables.rs`：Parquet の書き出し
  - 調査目的・対象、相対密度・稠度、試料採取方法のコードは、版ごとのコード表（地質・土質調査成果電子納品要領の付属資料）でラベルに直す
  - 土質名からコードを推定することはしない。`soil_code` / `soil_code_legacy` は XML に書かれたコードのまま
- `params/TKY2JGD.par`：旧日本測地系 → JGD2000 の変換パラメータ（国土地理院。リポジトリには入れていない）。地震補正のパラメータは意図的に置いていない
- `list_records.py`：検索 API の全ページを取り、今の ID・調査コードの一覧（`records.csv`）と元データの状態（`source_state.json`）を作る
- `fetch_xmls.py`：一覧にあって手元にない柱状図 XML を取得し、版ごとのディレクトリに置く
- `rekey_xmls.py`：旧 ID の名前の XML を今の ID に変える（2026-12-04 に実行済み。調査コードで突き合わせ、食い違えば止まる）
- `build.sql` / `build.sh`：パイプライン本体
- `catalog/`：カタログに載せる手書きの情報
  - `metadata.yaml`、`*/metadata.yaml`：タイトル・説明・提供者・ライセンス
  - `AGENTS.md`、`*/AGENTS.md`：AI 向けの利用ガイド（`${BASE_URL}` は build.sh が置換）
  - `columns.json`：列の説明（`table:columns` に書き込む）
  - `*/README.extra.md`：README に追記する結合のしかたとコード例
  - 上の2つは共通の [`common/finalize.sh`](../common/finalize.sh) が portolan の生成物に反映する

## 既知の制約

- 要素の重複・欠落で boring-parser が読めない XML（40本）と、経度緯度が読めない XML（12本）は含まれない（`data/kunijiban/staging/errors.log`）。
  孔口標高が空か数として読めない753本は含め、`ground_level_m` を NULL にしている（`src/bed.rs` の `REQUIRE_GROUND_LEVEL`）
- Ver 2.10 の一部（約570本）は色調名を仕様と違う要素（`色調_状態`）に書いていて、boring-parser 0.5.0 がこれを読まないため色調が入らない
- 水位の測定日は `YYYY-MM-DD` / `YYYY/MM/DD` で、1950年〜実行日の範囲のものだけを日付として扱う
- KuniJiban のレコードは消さずにそのまま載せている。同じボーリングの二重登録（約7,000組）、座標だけが同じ別々のボーリング（約6,000地点）、
  仕様書の記入例とみられるもの（9本）も含む。見分け方はカタログの AGENTS.md に書いた

## 公開（Cloudflare R2）

カタログのディレクトリをそのまま R2 バケット `portolan` の `kunijiban/` に置き、
https://portolan.groovyjovy.dev/kunijiban/ として配信する。手元から実行する。

```bash
# 初回だけ: バケット・CORS・カスタムドメインを作る
cloudflare/setup.sh
# BASE_URL を指定してビルドしたあとに
cloudflare/deploy.sh kunijiban
```

[`deploy.sh`](../cloudflare/deploy.sh)（全データセット共通）は、wrangler のログインと、公開 URL で作ったビルドかどうかを確かめてから次を行う。

- 拡張子ごとに Content-Type を付けてアップロード（`.portolan/` は上げない）
- `build/source_state.json` から `freshness.json` を作って置く（元データの毎日の確認はまだない）
- 公開後の確認（200 / Range の 206 / CORS / 存在しないファイルの 404）

Portolan はブラウザからの Range 読みのため CORS で `Content-Range` などの公開を求める。[`cors.json`](../cloudflare/cors.json) で設定する。
wrangler では R2 のオブジェクトを一覧できないので、ローカルから消えたファイルは R2 に残る（`wrangler r2 object delete` で消す）。
