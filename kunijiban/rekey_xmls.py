"""手元の BED XML（<旧ID>.xml）を、KuniJiban の今の ID（<新ID>.xml）に名前を変える。

  python3 kunijiban/rekey_xmls.py <XMLのルート> <一覧のディレクトリ> [--apply]

  XMLのルート      ver_1_10/ 〜 ver_4_00/ を含むディレクトリ（例: ~/playground/cesiumtiles-rs）
  一覧のディレクトリ list_records.py の出力（例: data/kunijiban/listing/2026-12-04）

KuniJiban は ID を「旧 ID × 1000 ＋ ランダムな3桁」に振り直したので、新 ID // 1000 で旧 ID と対応させる。
念のため調査コードも、旧 ID 時代の一覧（cesium-starter の page_jsons と sync_*）と突き合わせ、
1件でも食い違えば何も変えずに止める。

--apply を付けたときだけ変更する（既定は計画の表示だけ）。
  - 今の一覧にある        → 同じディレクトリ内で <新ID>.xml に名前を変える
  - 旧一覧にあり今はない  → KuniJiban から削除されたもの。<XMLのルート>/deleted_from_kunijiban/<ver>/ に移す
  - どちらの一覧にもない  → 触らない（報告だけ）
対応表（mapping.csv）を一覧のディレクトリに書く。元に戻すときは 新ID // 1000 が旧 ID。
"""

import csv
import glob
import json
import sys
from collections import Counter
from pathlib import Path

VERSIONS = ["ver_1_10", "ver_2_00", "ver_2_01", "ver_2_10", "ver_3_00", "ver_4_00"]
OLD_LISTINGS = Path.home() / "src/cesium-starter"


def load_live(listing: Path) -> dict[int, dict]:
    """今の一覧（旧 ID → レコード）。records.csv がなければ取得済みのページから作る（ドライラン用）"""
    live = {}
    for f in (listing / "pages").glob("*.json"):
        for v in json.loads(f.read_text())["data"]["values"]:
            live[v["id"] // 1000] = v
    return live


def load_old_codes() -> dict[int, str]:
    codes = {}
    files = glob.glob(f"{OLD_LISTINGS}/page_jsons/*.json") + glob.glob(f"{OLD_LISTINGS}/sync_*/live_pages/*.json")
    for f in files:
        try:
            for v in json.load(open(f))["data"]["values"]:
                codes[v["id"]] = v["code"]
        except Exception:
            pass
    for f in glob.glob(f"{OLD_LISTINGS}/sync_*/new_records.json"):
        for v in json.load(open(f)):
            codes[v["id"]] = v["code"]
    return codes


def main() -> None:
    xml_root, listing = Path(sys.argv[1]).expanduser(), Path(sys.argv[2])
    apply = "--apply" in sys.argv
    complete = (listing / "records.csv").exists()
    if apply and not complete:
        sys.exit("一覧の取得が終わっていない（records.csv がない）。list_records.py を最後まで実行すること")

    live, old_codes = load_live(listing), load_old_codes()
    plan, status = [], Counter()
    for ver in VERSIONS:
        for path in sorted((xml_root / ver).glob("*.xml")):
            stem = path.stem
            if not stem.isdigit() or len(stem) > 6:
                status["already_new_or_other"] += 1  # 振り直し済み（再実行時）など
                continue
            old = int(stem)
            rec = live.get(old)
            if rec:
                known = old_codes.get(old)
                if known is not None and known != rec["code"]:
                    plan.append((ver, old, rec["id"], rec["code"], known, "code_mismatch"))
                    status["code_mismatch"] += 1
                    continue
                plan.append((ver, old, rec["id"], rec["code"], known, "renamed"))
                status["renamed"] += 1
            elif old in old_codes:
                plan.append((ver, old, None, None, old_codes[old], "deleted"))
                status["deleted"] += 1
            else:
                plan.append((ver, old, None, None, None, "not_listed"))
                status["not_listed"] += 1

    dupes = [o for o, n in Counter(p[1] for p in plan).items() if n > 1]
    print(f"一覧: 今 {len(live)} 件{'（取得途中）' if not complete else ''}、旧 {len(old_codes)} 件")
    print("計画:", dict(status), f"、同じ旧IDが複数のディレクトリに {len(dupes)} 件")
    for p in [p for p in plan if p[5] == "code_mismatch"][:10]:
        print("  調査コードの食い違い", p)
    if status["code_mismatch"]:
        sys.exit("調査コードが食い違うものがあるので止める")
    if dupes:
        sys.exit(f"同じ旧 ID のファイルが複数ある: {dupes[:10]}")

    if not apply:
        print("（ドライラン。変更するには --apply を付ける）")
        return

    with (listing / "mapping.csv").open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["ver", "old_id", "new_id", "code", "old_code", "status"])
        w.writerows(plan)
    for ver, old, new, _, _, st in plan:
        src = xml_root / ver / f"{old}.xml"
        if st == "renamed":
            src.rename(xml_root / ver / f"{new}.xml")
        elif st == "deleted":
            dst = xml_root / "deleted_from_kunijiban" / ver
            dst.mkdir(parents=True, exist_ok=True)
            src.rename(dst / src.name)
    print(f"変更しました。対応表: {listing / 'mapping.csv'}")


if __name__ == "__main__":
    main()
