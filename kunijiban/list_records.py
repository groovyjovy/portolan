"""KuniJiban の検索 API の全ページを取得し、今の ID と調査コードの一覧を作る。

  python3 kunijiban/list_records.py [出力ディレクトリ]   （リポジトリのルートから）

既定の出力: data/kunijiban/listing/<今日の日付>/
  pages/<N>.json   API の応答そのもの（取得済みのページは飛ばすので、途中で止めても再開できる）
  records.csv      全レコード（id, old_id, code, source_code, …, page）
  source_state.json  一覧の時点の元データの状態（最大 id・総件数）。公開時に freshness.json の built に使う

KuniJiban は 2026年9〜10月に ID を「旧 ID × 1000 ＋ ランダムな3桁」へ振り直した。
新しい ID は推測できないので、この一覧が手元の XML（旧 ID のファイル名）と今の ID を結ぶ唯一の情報源になる。
"""

import csv
import json
import sys
import time
import urllib.request
from datetime import date, datetime, timezone
from pathlib import Path

URL = (
    "https://www.kunijiban.pwri.go.jp/viewer/server/search.php"
    "?soiltest_result=0&bbox=57.598333%2C109.544722%2C1.933333%2C163.806111&page={}"
)
USER_AGENT = "groovyjovy-portolan/0.1 (+https://github.com/groovyjovy/portolan)"
INTERVAL = 0.5
FIELDS = ["id", "old_id", "code", "source_code", "latitude", "longitude", "survey_name", "project_name", "client_name",
          "boring_xml_url", "soiltest_xml_url", "page"]


def fetch(page: int) -> dict:
    req = urllib.request.Request(URL.format(page), headers={"User-Agent": USER_AGENT})
    for attempt in range(6):
        try:
            with urllib.request.urlopen(req, timeout=60) as res:
                return json.load(res)
        except Exception as e:  # 一時的な障害は待って再試行する
            wait = min(2 ** (attempt + 1), 120)
            print(f"  page {page}: {e}（{wait}秒後に再試行）", flush=True)
            time.sleep(wait)
    raise RuntimeError(f"page {page} を取得できない")


def main() -> None:
    root = Path(__file__).resolve().parents[1]
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else root / "data/kunijiban/listing" / date.today().isoformat()
    pages_dir = out / "pages"
    pages_dir.mkdir(parents=True, exist_ok=True)

    first = fetch(1)
    (pages_dir / "1.json").write_text(json.dumps(first, ensure_ascii=False))
    meta = first["data"]["meta"]
    print(f"総件数 {meta['total']}、{meta['pages']} ページ", flush=True)

    for page in range(2, meta["pages"] + 1):
        path = pages_dir / f"{page}.json"
        if path.exists():
            continue
        path.write_text(json.dumps(fetch(page), ensure_ascii=False))
        if page % 500 == 0:
            print(f"  {page} / {meta['pages']}", flush=True)
        time.sleep(INTERVAL)

    # まとめ: 全ページの件数・重複・取得中の総件数の変化を確かめてから CSV にする
    rows, totals = {}, set()
    for page in range(1, meta["pages"] + 1):
        d = json.loads((pages_dir / f"{page}.json").read_text())["data"]
        totals.add(d["meta"]["total"])
        for v in d["values"]:
            rows.setdefault(v["id"], {**v, "old_id": v["id"] // 1000, "page": page})
    with (out / "records.csv").open("w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=FIELDS, extrasaction="ignore")
        w.writeheader()
        w.writerows(sorted(rows.values(), key=lambda r: -r["id"]))
    print(f"異なる ID {len(rows)} 件、取得中に見えた総件数 {sorted(totals)}", flush=True)
    if len(totals) != 1 or len(rows) != meta["total"]:
        sys.exit("取得中に件数が変わった。境目付近のページを取り直すこと")
    state = {"max_id": max(rows), "total": len(rows),
             "listed_at": datetime.now(timezone.utc).isoformat(timespec="seconds")}
    (out / "source_state.json").write_text(json.dumps(state, indent=2) + "\n")


if __name__ == "__main__":
    main()
