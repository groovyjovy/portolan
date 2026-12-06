"""BED XML から、borehole-db-maker（nusamai-geological）が取り出さない項目を抜き出す。

  python3 -I kunijiban/extract_bed.py <XMLのルート> <出力ディレクトリ>   （build.sh から呼ばれる）

<XMLのルート>/ver_*/<ID>.xml を読み、出力ディレクトリに JSON Lines を書く（観察記事に改行やカンマが入るため CSV にしない）。
  survey.jsonl               1本ごとの調査情報（調査会社・目的・対象・住所・調査期間の原文）
  colors.jsonl               色調の区間
  descriptions.jsonl         観察記事の区間
  density_consistency.jsonl  相対密度・相対稠度の区間
  samples.jsonl              試料採取

コードは版ごとのコード表でラベルに直す（地質・土質調査成果電子納品要領の付属資料、Ver 1.10 / 2.10 / 3.00 / 4.00）。
表にないコードはラベルを空にし、コードの原文は必ず残す。調査期間の日付の解釈は build.sql で行う。
技術者の氏名・資格の登録番号・電話番号は、個人の情報なので取り出さない。
"""

import json
import os
import re
import sys
import xml.etree.ElementTree as ET
from collections import Counter
from multiprocessing import Pool
from pathlib import Path

VERSIONS = ["ver_1_10", "ver_2_00", "ver_2_01", "ver_2_10", "ver_3_00", "ver_4_00"]
TABLES = ["survey", "colors", "descriptions", "density_consistency", "samples"]

# 調査目的・調査対象。01〜17 はどの版でも同じ。4.00 で「その他」が 99 に移り、ダム・自然斜面が加わった
PURPOSE = {
    "01": "道路", "02": "鉄道", "03": "空港", "04": "港湾", "05": "下水道", "06": "上水道", "07": "工業用水",
    "08": "河川", "09": "砂防", "10": "海岸・海洋", "11": "農業", "12": "発送電", "13": "都市計画", "14": "建築",
    "15": "土地造成", "16": "資源開発", "17": "資源備蓄・廃棄物貯蔵",
}
PURPOSE_OLD = {**PURPOSE, "18": "その他"}
PURPOSE_400 = {**PURPOSE, "19": "ダム", "99": "その他"}
TARGET = {
    "01": "構造物基礎", "02": "舗装路盤（道路路盤・空港路盤）", "03": "鉄道路盤", "04": "トンネル・地下空洞",
    "05": "橋梁・高架", "06": "ダム・溜池", "07": "地上水路", "08": "地下水路", "09": "護岸", "10": "砂防",
    "11": "掘削・掘削のり面", "12": "盛土・埋立て盛土のり面", "13": "地すべり・斜面崩壊", "14": "環境",
    "15": "地盤沈下", "17": "水資源調査", "18": "地熱温泉調査", "19": "資源調査", "20": "岩石（土）材料調査",
}
TARGET_OLD = {**TARGET, "16": "地震", "21": "その他"}
TARGET_400 = {**TARGET, "16": "地震・耐震", "22": "自然斜面", "99": "その他"}

# 相対密度・相対稠度。3.00 までは 0〜9、4.00 は 00・10〜50・99 なので、コードの値で区別できる
# （3.00 以前のものがまれに 01 のようにゼロ埋めされているので、10 未満はゼロを外して引く）。
# 相対稠度は 4.00 で区分そのものが変わった（旧の「硬い」と新の「硬い」は別の段階）
DENSITY = {
    "1": "非常に緩い", "2": "緩い", "3": "中ぐらい", "4": "密な", "5": "非常に密な", "9": "その他",
    "10": "非常に緩い", "20": "緩い", "30": "中ぐらい", "40": "密な", "50": "非常に密な", "99": "その他",
}
CONSISTENCY = {
    "1": "軟らかい", "2": "中位", "3": "硬い", "4": "非常に硬い", "5": "固結した", "9": "その他",
    "10": "非常に軟らかい", "20": "軟らかい", "30": "締まった", "40": "硬い", "50": "非常に硬い", "99": "その他",
}
BLANK_CODES = {"", "0", "00"}
OTHER_CODES = {"9", "99"}

# 試料採取方法。版ごとに足されたり外されたりしたが、同じコードが別の意味になったことはない
METHOD = {
    "100": "標準貫入試験",
    "200": "固定ピストン式シンウォールサンプラー（水圧式）",
    "250": "固定ピストン式シンウォールサンプラー（エクステンションロッド式）",
    "300": "ロータリー式二重管サンプラー",
    "350": "ロータリー式スリーブ内蔵二重管サンプラー",
    "400": "ロータリー式三重管サンプラー",
    "450": "ロータリー式チューブサンプリング",
    "500": "その他",  # 1.10 の「その他」。2.x / 3.00 のファイルでも使われている
    "501": "フリーピストン式シンウォールサンプラー",
    "502": "オープンドライブサンプラー",
    "503": "追い切りサンプラー",
    "504": "水圧式（オスターバーグ型）サンプラー",
    "505": "コンポジットサンプラー",
    "506": "リジッドサンプラー",
    "507": "フォイルサンプラー",
    "508": "サンドサンプラー",
    "509": "コアバレルによるサンプリング",
    "510": "オーガー",
    "999": "その他",
}


def text(e, path):
    v = e.findtext(path)
    if v is None:
        return None
    v = v.replace("\r\n", "\n").strip()
    return v or None


def depth(e, path):
    try:
        return float(text(e, path))
    except (TypeError, ValueError):
        return None


def code2(v):
    # 調査目的・対象は「1」のようにゼロ埋めされていないことがある
    return v.zfill(2) if v and v.isdigit() and len(v) == 1 else v


def scale_code(v):
    # 01〜09 は 3.00 以前の区分のゼロ埋めなので、1〜9 として引く。00 は 0（空白）になる
    return str(int(v)) if v.isdigit() and int(v) < 10 else v


def label(table, code, state=None):
    # 「その他」なら記入された状態を、表にないコードなら記入された状態（なければ空）を使う
    if code in OTHER_CODES and state:
        return state
    return table.get(code) or state


def from_bottoms(elements, bottom_path):
    """下端深度だけが書かれた区間に、1つ前の下端を上端として付ける（XML に書かれた順）。"""
    top = 0.0
    for e in elements:
        bottom = depth(e, bottom_path)
        yield e, top, bottom
        if bottom is not None:
            top = bottom


def survey_date(root, which):
    v = text(root, f".//調査期間/調査期間_{which}年月日")
    if v:
        return v
    # 1.10 は年・月・日が別の要素
    parts = [text(root, f".//調査期間/調査期間_{which}{u}") for u in ("年", "月", "日")]
    if not parts[0]:
        return None
    return "-".join(p.zfill(2) for p in parts if p)


def extract(path):
    raw = path.read_bytes().decode("cp932", errors="replace")
    m = re.search(r'DTD_version="([^"]+)"', raw)
    version = m.group(1) if m else None
    raw = re.sub(r"<\?xml[^>]*\?>|<!DOCTYPE[^>]*>", "", raw, count=2)
    try:
        root = ET.fromstring(raw)
    except ET.ParseError:
        return path.stem, None
    bid = path.stem
    new = version == "4.00"
    purpose_code = code2(text(root, ".//調査基本情報/調査目的"))
    target_code = code2(text(root, ".//調査基本情報/調査対象"))
    rows = {t: [] for t in TABLES}
    rows["survey"].append({
        "borehole_id": bid,
        "survey_company": text(root, ".//調査会社/調査会社_名称"),
        "survey_purpose_code": purpose_code,
        "survey_purpose": (PURPOSE_400 if new else PURPOSE_OLD).get(purpose_code),
        "survey_target_code": target_code,
        "survey_target": (TARGET_400 if new else TARGET_OLD).get(target_code),
        "survey_address": text(root, ".//調査位置/調査位置住所"),
        "survey_start_date_raw": survey_date(root, "開始"),
        "survey_end_date_raw": survey_date(root, "終了"),
    })

    core = root.find("コア情報")
    if core is None:
        return bid, rows
    for e, top, bottom in from_bottoms(core.findall("色調"), "色調_下端深度"):
        name = text(e, "色調_色調名") or text(e, "色調_状態")  # 1.10 は「状態」に色調名が入る
        if name:
            rows["colors"].append({"borehole_id": bid, "depth_top_m": top, "depth_bottom_m": bottom, "color": name})
    for e in core.findall("観察記事"):
        note = text(e, "観察記事_記事")
        if note:
            rows["descriptions"].append({
                "borehole_id": bid, "depth_top_m": depth(e, "観察記事_上端深度"),
                "depth_bottom_m": depth(e, "観察記事_下端深度"), "description": note,
            })
    for e, top, bottom in from_bottoms(core.findall("相対密度稠度"), "相対密度稠度_下端深度"):
        dc_raw, ds = text(e, "相対密度_コード") or "", text(e, "相対密度_状態")
        cc_raw, cs = text(e, "相対稠度_コード") or "", text(e, "相対稠度_状態")
        dc, cc = scale_code(dc_raw), scale_code(cc_raw)
        if dc in BLANK_CODES and cc in BLANK_CODES and not ds and not cs:
            continue  # 区切りのためだけの空の区間
        rows["density_consistency"].append({
            "borehole_id": bid, "depth_top_m": top, "depth_bottom_m": bottom,
            "relative_density_code": dc_raw or None,
            "relative_density": None if dc in BLANK_CODES else label(DENSITY, dc, ds),
            "relative_consistency_code": cc_raw or None,
            "relative_consistency": None if cc in BLANK_CODES else label(CONSISTENCY, cc, cs),
        })
    for e in core.findall("試料採取"):
        method_code = text(e, "試料採取_採取方法コード")
        tests = [t.text.strip() for t in e.findall("試料採取_試験名") if t.text and t.text.strip()]
        r = {
            "borehole_id": bid, "sample_no": text(e, "試料採取_試料番号"),
            "depth_top_m": depth(e, "試料採取_上端深度"), "depth_bottom_m": depth(e, "試料採取_下端深度"),
            "method_code": method_code, "method": METHOD.get(method_code),
            "method_text": text(e, "試料採取_採取方法"), "tests": tests,
        }
        if any(v for k, v in r.items() if k != "borehole_id"):
            rows["samples"].append(r)
    return bid, rows


def main() -> None:
    xml_dir, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    files = sorted(p for v in VERSIONS for p in (xml_dir / v).glob("*.xml") if p.stem.isdigit())
    outputs = {t: (out / f"{t}.jsonl").open("w", encoding="utf-8") for t in TABLES}
    counts, failed = Counter(), []
    with Pool() as pool:
        for bid, rows in pool.imap_unordered(extract, files, chunksize=500):
            if rows is None:
                failed.append(bid)
                continue
            for t, rs in rows.items():
                for r in rs:
                    outputs[t].write(json.dumps(r, ensure_ascii=False) + "\n")
                counts[t] += len(rs)
    for f in outputs.values():
        f.close()
    (out / "extract_failed.txt").write_text("".join(f"{b}\n" for b in sorted(failed)))
    print(f"XML {len(files)} 件（解釈できず {len(failed)} 件）: " + ", ".join(f"{t} {counts[t]}" for t in TABLES))


if __name__ == "__main__":
    main()
