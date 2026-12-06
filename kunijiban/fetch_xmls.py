"""一覧（list_records.py の records.csv）にあって手元にない柱状図 XML を KuniJiban から取得する。

  python3 kunijiban/fetch_xmls.py <XMLのルート> <一覧のディレクトリ>   （リポジトリのルートから）

  XMLのルート      ver_1_10/ 〜 ver_4_00/ を含むディレクトリ（例: ~/playground/cesiumtiles-rs）
  一覧のディレクトリ 例: data/kunijiban/listing/2026-12-04

取得した XML は DTD_version を見て <XMLのルート>/ver_X_XX/<ID>.xml に置く。知らない版は unknown_version/ に置く。
KuniJiban は存在しない ID にもステータス 200 でエラーの HTML を返すので、中身が XML かどうかで判定する。
取得済みのファイルは飛ばすので、途中で止めても再開できる。失敗した ID は一覧のディレクトリの fetch_failed.txt に書く。
"""

import csv
import re
import sys
import time
import urllib.request
from collections import Counter
from pathlib import Path

URL = "https://www.kunijiban.pwri.go.jp/viewer/refer/?data=boring&type=xml&id={}"
USER_AGENT = "groovyjovy-portolan/0.1 (+https://github.com/groovyjovy/portolan)"
INTERVAL = 0.5
VERSIONS = {"1.10", "2.00", "2.01", "2.10", "3.00", "4.00"}


def local_ids(root: Path) -> set[int]:
    ids = set()
    for d in list(root.glob("ver_*")) + [root / "unknown_version"]:
        ids |= {int(p.stem) for p in d.glob("*.xml") if p.stem.isdigit()}
    return ids


def fetch(id_: int) -> bytes:
    req = urllib.request.Request(URL.format(id_), headers={"User-Agent": USER_AGENT})
    for attempt in range(5):
        try:
            with urllib.request.urlopen(req, timeout=60) as res:
                return res.read()
        except Exception as e:
            wait = min(2 ** (attempt + 1), 60)
            print(f"  {id_}: {e}（{wait}秒後に再試行）", flush=True)
            time.sleep(wait)
    raise RuntimeError("再試行の上限")


def main() -> None:
    root, listing = Path(sys.argv[1]).expanduser(), Path(sys.argv[2])
    rows = list(csv.DictReader((listing / "records.csv").open(encoding="utf-8")))
    have = local_ids(root)
    targets = [int(r["id"]) for r in rows if r["boring_xml_url"] not in ("", "0") and int(r["id"]) not in have]
    print(f"取得対象 {len(targets)} 件", flush=True)

    result, failed = Counter(), []
    for i, id_ in enumerate(targets, 1):
        try:
            body = fetch(id_)
        except RuntimeError:
            failed.append(id_); result["failed"] += 1
            continue
        head = body[:2000]
        m = re.search(rb'DTD_version="([^"]+)"', head)
        if not head.lstrip().startswith(b"<?xml") or m is None:
            failed.append(id_); result["not_xml"] += 1
        else:
            ver = m.group(1).decode()
            d = root / (f"ver_{ver.replace('.', '_')}" if ver in VERSIONS else "unknown_version")
            d.mkdir(exist_ok=True)
            (d / f"{id_}.xml").write_bytes(body)
            result[ver] += 1
        if i % 500 == 0:
            print(f"  {i} / {len(targets)} {dict(result)}", flush=True)
        time.sleep(INTERVAL)

    (listing / "fetch_failed.txt").write_text("".join(f"{x}\n" for x in failed))
    print(f"完了 {dict(result)}、失敗 {len(failed)} 件", flush=True)


if __name__ == "__main__":
    main()
