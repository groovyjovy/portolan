#!/bin/bash
# 【一度きり】Portolan カタログ用の R2 バケットを作り、CORS とカスタムドメインを設定する。
#
#   cloudflare/setup.sh
#
# 前提: `npx wrangler login` 済み（`npx wrangler whoami` で確認）。
# Portolan はブラウザや AI から HTTP Range でファイルの一部だけを読むので、
# どのオリジンからでも GET / HEAD でき、Content-Range などが見える CORS にする。
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
source "$HERE/config.sh"
wrangler() { npx --yes wrangler@4 "$@"; }

echo "== バケット $R2_BUCKET"
wrangler r2 bucket create "$R2_BUCKET" || echo "（すでにあれば、このエラーは無視してよい）"

echo "== CORS"
wrangler r2 bucket cors set "$R2_BUCKET" --file "$HERE/cors.json" --force
wrangler r2 bucket cors list "$R2_BUCKET"

echo "== カスタムドメイン $R2_DOMAIN"
wrangler r2 bucket domain add "$R2_BUCKET" --domain "$R2_DOMAIN" --zone-id "$CLOUDFLARE_ZONE_ID" --min-tls 1.2 --force
wrangler r2 bucket domain list "$R2_BUCKET"
