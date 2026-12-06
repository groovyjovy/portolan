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

echo "== 1. BED XML → Parquet"
inputs=()
for v in ver_1_10 ver_2_00 ver_2_01 ver_2_10 ver_3_00 ver_4_00; do inputs+=(-i "$XML_DIR/$v"); done
cargo run --release --quiet --manifest-path "$HERE/Cargo.toml" --bin borehole-db-maker -- "${inputs[@]}" -o "$OUT/staging" -v \
  2> "$OUT/staging/errors.log" | tail -1

echo "== 2. BED XML から残りの項目を取り出す（調査情報・色調・観察記事・相対密度稠度・試料採取）"
python3 -I "$HERE/extract_bed.py" "$XML_DIR" "$OUT/staging"

echo "== 3. 表を整える（DuckDB）"
duckdb -c ".read $HERE/build.sql"

echo "== 4. 地点を GeoParquet 1.1 にする（GDAL）"
ogr2ogr -f Parquet "$CATALOG/boreholes/boreholes.parquet" "$OUT/build/boreholes_sorted.parquet" \
  -nln boreholes -lco COMPRESSION=ZSTD -lco ROW_GROUP_SIZE=30000 \
  -lco WRITE_COVERING_BBOX=YES -lco GEOMETRY_ENCODING=WKB

echo "== 5. Portolan カタログ"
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
python3 "$ROOT/common/finalize.py" columns "$CATALOG" "$HERE/catalog/columns.json"
(cd "$CATALOG" && portolan readme > /dev/null)
python3 "$ROOT/common/finalize.py" readme "$CATALOG" "$HERE/catalog" "$BASE_URL"

echo "== 6. 検証"
(cd "$CATALOG" && portolan check)
