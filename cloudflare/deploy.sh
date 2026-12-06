#!/bin/bash
# データセットごとの build.sh で作ったカタログを R2 に上げ、公開されたことを確かめる。
#
# 使い方（リポジトリのルートから）:
#   cloudflare/deploy.sh <データセット名>      例: cloudflare/deploy.sh kunijiban
#
# data/<データセット名>/catalog/ を https://portolan.groovyjovy.dev/<データセット名>/ に置く。
# 先に BASE_URL にその URL を指定してビルドしておくこと（クエリ例に埋め込まれる）。
#
# wrangler には R2 のオブジェクトを一覧するコマンドがないので、ローカルから消えたファイルは R2 に残る。
# 消すときは npx wrangler r2 object delete portolan/<データセット名>/<パス> --remote

set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
source "$HERE/config.sh"
NAME="${1:?データセット名を指定してください（例: kunijiban）}"
ROOT="$(cd "$HERE/.." && pwd)"
CATALOG="$ROOT/data/$NAME/catalog"
PUBLIC_URL="https://$R2_DOMAIN/$NAME"
CACHE="public, max-age=3600"
# wrangler は標準入力を読むことがあるので、ループの中では /dev/null をつなぐ
wrangler() { npx --yes wrangler@4 "$@" < /dev/null; }

echo "== 確認"
if ! wrangler whoami 2>/dev/null | grep -q "$CLOUDFLARE_ACCOUNT_ID"; then
  echo "wrangler が $CLOUDFLARE_ACCOUNT_ID にログインしていません（npx wrangler login）" >&2
  exit 1
fi
if [[ ! -f "$CATALOG/catalog.json" ]]; then
  echo "$CATALOG がありません。先に build.sh を実行してください" >&2
  exit 1
fi
# BASE_URL を省略したビルド（クエリ例が相対パス）を誤って公開しない
if ! grep -q "$PUBLIC_URL" "$CATALOG/AGENTS.md"; then
  echo "AGENTS.md に $PUBLIC_URL が入っていません。BASE_URL を指定して build.sh をやり直してください" >&2
  exit 1
fi

content_type() {
  case "$1" in
    *.parquet) echo "application/vnd.apache.parquet" ;;
    *.json) echo "application/json" ;;
    *.md) echo "text/markdown; charset=utf-8" ;;
    *.jpg) echo "image/jpeg" ;;
    *) echo "application/octet-stream" ;;
  esac
}

echo "== アップロード（$R2_BUCKET/$NAME/）"
# .portolan/ は portolan-cli の作業用のファイル。カタログ直下にもコレクションの下にもあるので、どの階層でも上げない
files=$(cd "$CATALOG" && find . -type f -not -path '*/.portolan/*' | sed 's|^\./||' | sort)
for f in $files; do
  wrangler r2 object put "$R2_BUCKET/$NAME/$f" --file "$CATALOG/$f" --remote \
    --content-type "$(content_type "$f")" --cache-control "$CACHE" > /dev/null
  echo "  $f"
done

# 元データの状態（build.sh が build/source_state.json に写したもの）を freshness.json として置く。
# 毎日の確認はまだないので、latest も built と同じ（一覧を取った時点の状態）にする
STATE_FILE="$ROOT/data/$NAME/build/source_state.json"
if [[ -f "$STATE_FILE" ]]; then
  echo "== freshness.json"
  tmp=$(mktemp -d)
  python3 - "$STATE_FILE" "$NAME" > "$tmp/freshness.json" <<'PY'
import json, sys
source, name = json.load(open(sys.argv[1])), sys.argv[2]
state = {k: v for k, v in source.items() if k in ("max_id", "total")}
print(json.dumps({"dataset": name, "built": state, "latest": state,
                  "checked_at": source.get("listed_at"), "changed": False}, ensure_ascii=False, indent=2))
PY
  cat "$tmp/freshness.json"
  wrangler r2 object put "$R2_BUCKET/$NAME/freshness.json" --file "$tmp/freshness.json" --remote \
    --content-type "application/json" --cache-control "public, max-age=300" > /dev/null
  rm -rf "$tmp"
fi

echo "== 公開の確認"
# カスタムドメインをつないだ直後は少し待たないと届かない
for _ in $(seq 30); do
  [[ "$(curl -s -o /dev/null -w '%{http_code}' "$PUBLIC_URL/catalog.json")" == 200 ]] && break
  sleep 5
done
# Range と CORS は、カタログ内の最初の Parquet で確かめる
sample=$(echo "$files" | grep '\.parquet$' | head -1)
check() {
  local label=$1 expected=$2 actual=$3
  if [[ "$actual" == "$expected"* ]]; then echo "  ok  $label: $actual"; else echo "  NG  $label: ${actual}（期待値 ${expected}）"; fail=1; fi
}
fail=0
check "catalog.json" "200 application/json" \
  "$(curl -s -o /dev/null -w '%{http_code} %{content_type}' "$PUBLIC_URL/catalog.json")"
check "AGENTS.md" "200 text/markdown" \
  "$(curl -s -o /dev/null -w '%{http_code} %{content_type}' "$PUBLIC_URL/AGENTS.md")"
check "Range 読み" "206" \
  "$(curl -s -o /dev/null -w '%{http_code}' -r 0-3 "$PUBLIC_URL/$sample")"
check "CORS" "Content-Range" \
  "$(curl -s -D - -o /dev/null -H 'Origin: https://example.com' -r 0-3 "$PUBLIC_URL/$sample" \
     | tr -d '\r' | grep -i '^access-control-expose-headers:' | grep -o 'Content-Range' || echo なし)"
check "存在しないファイル" "404" \
  "$(curl -s -o /dev/null -w '%{http_code}' "$PUBLIC_URL/no-such-file.parquet")"
[[ $fail == 0 ]] && echo "公開しました: $PUBLIC_URL/catalog.json" || exit 1
