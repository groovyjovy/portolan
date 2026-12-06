#!/bin/bash
# KuniJiban の BED XML から Portolan カタログを作る。
#
# 使い方（リポジトリのルートから）:
#   KUNIJIBAN_XML_DIR=~/playground/cesiumtiles-rs BASE_URL=https://example.com/kunijiban kunijiban/build.sh
#
#   KUNIJIBAN_XML_DIR  ver_1_10 〜 ver_4_00 のディレクトリを含む場所
#   BASE_URL           カタログの公開URL（AGENTS.md / README.md のクエリ例に埋め込む）。省略時は "."
#   KUNIJIBAN_LISTING  XML をそろえるのに使った一覧（list_records.py の出力）。指定すると、その時点の
#                      元データの状態を build/source_state.json に写し、cloudflare/deploy.sh が freshness.json の built に記録する。
#                      KuniJiban の code / source_code もこの一覧から付ける（省略すると空）
#
# 出力: data/kunijiban/catalog/（このディレクトリをそのまま公開する）

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HERE="$ROOT/kunijiban"
XML_DIR="${KUNIJIBAN_XML_DIR:?KUNIJIBAN_XML_DIR を指定してください}"
BASE_URL="${BASE_URL:-.}"
OUT="$ROOT/data/kunijiban"
CATALOG="$OUT/catalog"
COLLECTIONS=(boreholes layers spt water_levels colors descriptions density_consistency samples)
portolan() { uvx -q --from portolan-cli==0.8.0 portolan "$@"; }

cd "$ROOT"
# listing/（KuniJiban の一覧と ID の対応表）は消さない
rm -rf "$OUT/staging" "$OUT/build" "$CATALOG"
mkdir -p "$OUT/staging" "$OUT/build"
for c in "${COLLECTIONS[@]}"; do mkdir -p "$CATALOG/$c"; done
if [[ -n "${KUNIJIBAN_LISTING:-}" ]]; then
  cp "$KUNIJIBAN_LISTING/source_state.json" "$OUT/build/source_state.json"
  cp "$KUNIJIBAN_LISTING/records.csv" "$OUT/staging/listing.csv"
else
  # 一覧がなければ kunijiban_code / kunijiban_source_code は空になる
  echo "id,code,source_code" > "$OUT/staging/listing.csv"
fi

echo "== 1. BED XML → Parquet（9つの表。boring-parser で読む）"
inputs=()
for v in ver_1_10 ver_2_00 ver_2_01 ver_2_10 ver_3_00 ver_4_00; do inputs+=(-i "$XML_DIR/$v"); done
cargo run --release --quiet --manifest-path "$HERE/Cargo.toml" --bin borehole-db-maker -- "${inputs[@]}" -o "$OUT/staging" -v \
  2> "$OUT/staging/errors.log" | tail -1

echo "== 2. 表を整える（DuckDB）"
duckdb -c ".read $HERE/build.sql"

echo "== 3. 地点を GeoParquet 2.0 にする（DuckDB）"
# ジオメトリは Parquet の GEOMETRY 型（row group ごとの位置の統計つき）、CRS は EPSG:6668。
# DuckDB は geo メタデータに bbox 列の covering を書かないので、一度書いた geo メタデータに
# covering を足し、GEOPARQUET_VERSION 'NONE' で書き直すときに KV_METADATA として渡す
# bbox は float で持つ。そのまま丸めると点が外接矩形の外に出ることがあるので、外側へ丸める
float_round="LOAD spatial;
  CREATE MACRO float_down(v) AS CASE WHEN v::FLOAT > v THEN nextafter(v::FLOAT, '-inf'::FLOAT) ELSE v::FLOAT END;
  CREATE MACRO float_up(v) AS CASE WHEN v::FLOAT < v THEN nextafter(v::FLOAT, 'inf'::FLOAT) ELSE v::FLOAT END;"
with_bbox="SELECT * EXCLUDE (geometry), geometry,
  {'xmin': float_down(ST_XMin(geometry)), 'ymin': float_down(ST_YMin(geometry)),
   'xmax': float_up(ST_XMax(geometry)), 'ymax': float_up(ST_YMax(geometry))} AS geometry_bbox
  FROM '$OUT/build/boreholes_sorted.parquet'"
duckdb -c "$float_round COPY ($with_bbox) TO '$OUT/build/boreholes_v2.parquet' (FORMAT parquet, GEOPARQUET_VERSION 'V2');"
geo=$(duckdb -noheader -list -c "SELECT decode(value) FROM parquet_kv_metadata('$OUT/build/boreholes_v2.parquet') WHERE decode(key) = 'geo'" \
  | jq -c '.columns.geometry.covering = {bbox: {xmin: ["geometry_bbox", "xmin"], ymin: ["geometry_bbox", "ymin"],
                                               xmax: ["geometry_bbox", "xmax"], ymax: ["geometry_bbox", "ymax"]}}')
sq="'"
duckdb -c "$float_round COPY ($with_bbox) TO '$CATALOG/boreholes/boreholes.parquet'
  (FORMAT parquet, COMPRESSION zstd, ROW_GROUP_SIZE 30000, GEOPARQUET_VERSION 'NONE', KV_METADATA {geo: '${geo//$sq/$sq$sq}'});"

echo "== 4. Portolan カタログ"
portolan init "$CATALOG" --auto --id kunijiban --title "KuniJiban ボーリング柱状図" \
  --description "KuniJiban" --license other --license-url "https://www.kunijiban.pwri.go.jp/jp/terms.html" > /dev/null
printf 'tabular:\n  enabled: true\n' >> "$CATALOG/.portolan/config.yaml"

# 手書きのメタデータと AGENTS.md を配置（${BASE_URL} を置換）
place() { sed "s|\${BASE_URL}|$BASE_URL|g" "$1" > "$2"; }
place "$HERE/catalog/metadata.yaml" "$CATALOG/.portolan/metadata.yaml"
place "$HERE/catalog/AGENTS.md" "$CATALOG/AGENTS.md"
for c in "${COLLECTIONS[@]}"; do
  mkdir -p "$CATALOG/$c/.portolan"
  place "$HERE/catalog/$c/metadata.yaml" "$CATALOG/$c/.portolan/metadata.yaml"
  place "$HERE/catalog/$c/AGENTS.md" "$CATALOG/$c/AGENTS.md"
done

(cd "$CATALOG" && for c in "${COLLECTIONS[@]}"; do portolan add "$c/$c.parquet" > /dev/null; done)

# 地図に表示するための PMTiles（boreholes だけ。portolan-cli が tippecanoe で作り、リンク・アセット・スタイルを登録する）。
# スタイルは手書きのものを先に置いておくと、portolan はそれを使い、上書きしない
mkdir -p "$CATALOG/boreholes/styles"
cp "$HERE/catalog/boreholes/styles/default.json" "$CATALOG/boreholes/styles/"
(cd "$CATALOG" && {
  portolan config set pmtiles.layer boreholes --collection boreholes
  portolan config set pmtiles.include_cols borehole_id,borehole_name,survey_name,survey_year,total_depth_m,ground_level_m --collection boreholes
  portolan config set pmtiles.attribution '<a href="https://www.kunijiban.pwri.go.jp/">国土地盤情報検索サイト KuniJiban</a> の地盤情報を加工して作成' --collection boreholes
  portolan add boreholes/boreholes.parquet --pmtiles
} > "$OUT/build/pmtiles.log" 2>&1)

"$ROOT/common/finalize.sh" columns "$CATALOG" "$HERE/catalog/columns.json"
(cd "$CATALOG" && portolan readme > /dev/null)
"$ROOT/common/finalize.sh" readme "$CATALOG" "$HERE/catalog" "$BASE_URL"

echo "== 5. 検証"
(cd "$CATALOG" && portolan check)
