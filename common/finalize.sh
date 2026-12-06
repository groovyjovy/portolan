#!/bin/bash
# portolan が生成したカタログに、手書きの情報を足す。
#
#   finalize.sh columns <catalog_dir> <columns.json>         列の説明を各 collection.json に書き込む
#   finalize.sh readme <catalog_dir> <source_dir> <base_url>  生成された README.md を補う
#
# columns.json は {コレクションID: {列名: 説明}}。
# source_dir は手書きの情報を置いたディレクトリで、<コレクションID>/README.extra.md があれば
# 各コレクションの README の「## STAC Metadata」の前に差し込む（${BASE_URL} は置換する）。
#
# portolan add は列名と型だけを書き、既存の description は保持するので、columns は add の後に実行する。
# portolan 0.8.0 の README 生成は metadata.yaml の examples を出力しないため、readme は portolan readme の後に実行する。

set -euo pipefail

apply_columns() {
  local catalog=$1 columns_json=$2 id path tmp
  for id in $(jq -r 'keys[]' "$columns_json"); do
    path="$catalog/$id/collection.json"
    tmp=$(mktemp)
    jq --argjson cols "$(jq -c --arg id "$id" '.[$id]' "$columns_json")" --arg path "$path" '
      ([.["table:columns"][].name]) as $names
      | ($cols | keys - $names) as $missing
      | if ($missing | length) > 0
        then error("\($path): columns.json にあるがデータにない列: \($missing)")
        else . end
      | .["table:columns"] |= map(if $cols[.name] then .description = $cols[.name] else . end)
    ' "$path" > "$tmp"
    mv "$tmp" "$path"
  done
}

# README の最初の「## STAC Metadata」の前に、追記（末尾の空行は除く）と空行を差し込む
insert_before_stac() {
  local readme=$1 extra=$2
  awk -v extra="$extra" '
    !done && $0 == "## STAC Metadata" {
      n = 0
      while ((getline line < extra) > 0) lines[++n] = line
      while (n > 0 && lines[n] ~ /^[[:space:]]*$/) n--
      if (n > 0) sub(/[[:space:]]+$/, "", lines[n])
      for (i = 1; i <= n; i++) print lines[i]
      print ""
      done = 1
    }
    { print }
  ' "$readme" > "$readme.tmp"
  mv "$readme.tmp" "$readme"
}

patch_readmes() {
  local catalog=$1 source=$2 base_url=$3 name c readme extra
  # ルート README のコレクションへのリンクにディレクトリ名（catalog/）が付いてしまう
  name=$(basename "$catalog")
  sed -i '' "s|](${name}/|](./|g" "$catalog/README.md"

  for c in "$catalog"/*/collection.json; do
    c=$(dirname "$c")
    readme="$c/README.md"
    if ! jq -e 'any(.["table:columns"][]?; .name == "geometry")' "$c/collection.json" > /dev/null; then
      # ジオメトリのない表を GeoPandas で読む例になっているので pandas に直す
      sed -i '' -e 's/^import geopandas as gpd$/import pandas as pd/' \
        -e 's/gdf = gpd\.read_parquet(/df = pd.read_parquet(/g' \
        -e 's/print(gdf\.head())/print(df.head())/g' "$readme"
    fi
    if [[ -f "$source/$(basename "$c")/README.extra.md" ]]; then
      extra=$(mktemp)
      sed "s|\${BASE_URL}|$base_url|g" "$source/$(basename "$c")/README.extra.md" > "$extra"
      insert_before_stac "$readme" "$extra"
      rm "$extra"
    fi
  done
}

command=${1:?columns か readme を指定してください}
case "$command" in
  columns) apply_columns "$2" "$3" ;;
  readme) patch_readmes "$2" "$3" "$4" ;;
  *) echo "unknown command: $command" >&2; exit 1 ;;
esac
