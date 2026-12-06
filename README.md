# portolan

扱いにくい日本のオープンデータを、AI や DuckDB からそのまま読める [Portolan](https://github.com/portolan-sdi/portolan-spec) カタログにして公開する。

カタログは GeoParquet / Parquet の表と STAC のメタデータ、AI 向けの利用ガイド（`AGENTS.md`）でできている。
ファイルを丸ごとダウンロードしなくても、DuckDB などで HTTP の Range 読みをして必要な列と行だけを取れる。

## 公開しているカタログ

| データセット | 元データ | カタログ |
|---|---|---|
| [KuniJiban ボーリング柱状図](kunijiban/) | [国土地盤情報検索サイト KuniJiban](https://www.kunijiban.pwri.go.jp/) の BED XML（約20万本） | https://portolan.groovyjovy.dev/kunijiban/catalog.json |

```sql
-- DuckDB から
INSTALL httpfs; LOAD httpfs; INSTALL spatial; LOAD spatial;
SELECT count(*) FROM read_parquet('https://portolan.groovyjovy.dev/kunijiban/boreholes/boreholes.parquet');
```

AI エージェントには、カタログの `AGENTS.md`（例: https://portolan.groovyjovy.dev/kunijiban/AGENTS.md ）を最初に読ませる。

## 構成

```
kunijiban/     KuniJiban の取得・変換（build.sh）と、カタログに載せる手書きのメタデータ
common/        データセットに共通の後処理（portolan-cli の生成物に列の説明と README の追記を入れる）
cloudflare/    Cloudflare R2 への公開（setup.sh は初回だけ、deploy.sh は公開のたび）
data/          取得したデータと作ったカタログ（git には入れない）
```

BED XML は [boring-rs](https://github.com/groovyjovy/boring-rs) の boring-parser（crates.io）で読む。解析と変換は Rust と DuckDB で、Python は元データのダウンロードにだけ使っている。
