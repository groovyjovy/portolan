# AGENTS.md — 孔内水位（water_levels）

カタログ全体の説明はルートの `../AGENTS.md` を先に読むこと。

## 内容

1行 = 1回の孔内水位の測定。1本のボーリングに複数の測定があることが多い（掘削中・掘削後など）。
位置は持たない。`boreholes` と `borehole_id` で結合する。

## 注意

- `depth_m` は孔口からの水位の深さ（m）。地下水位の標高は `boreholes.ground_level_m - depth_m`
- 孔内水位は掘削中の泥水などの影響を受けるため、そのまま地下水位とみなすと誤ることがある。
  `drilling_status` / `drilling_status_code`（掘削中か掘削後か）や `remarks`（例: 清水位・被圧）を見て選ぶこと
- `drilling_status_code` は XML の値そのまま（1 作業開始時 / 2 作業中 / 3 作業終了時 / 4 掘削完了後 / 9 その他。Ver 2.10〜4.00 で共通、Ver 1.10 にはない）。
  `drilling_status` は XML に文言があればその原文、なければこのコードから埋めたもの。掘削完了後に測った水位に絞るなら `drilling_status_code = '4'`（1・3 は掘削の途中の、日々の作業開始時・終了時の測定）
- `measurement_date` は解釈できた日付のみ（DATE 型）。`1999-00-00` や `2001-` のように不完全なもの、1950年より前（和暦の取り違えとみられるもの）や未来の日付は NULL で、原文は `measurement_date_raw` に残っている
- 値は調査時点のもの。現在の地下水位とは限らない
