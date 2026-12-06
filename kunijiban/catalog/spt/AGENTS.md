# AGENTS.md — 標準貫入試験（spt）

カタログ全体の説明はルートの `../AGENTS.md` を先に読むこと。

## 内容

1行 = 1回の標準貫入試験。位置は持たない。`boreholes` と `borehole_id` で結合する。
行は `borehole_id` → `depth_m` の順に並んでいる。

## N値の読み方（重要）

- `blow_count` は XML の「合計打撃回数」そのもの。固い地盤では 30cm 貫入する前に50回で打ち切るため、
  **固い地盤ほど 50 で頭打ちになる**（全体の約3割が50以上）
- `penetration_mm` は合計貫入量（mm）。元データは Ver 4.00 が mm、それ以前が cm なので mm に揃えてある
- `n_value_converted` は打ち切りを補正した換算N値 = `blow_count × 300 / penetration_mm`（貫入量が300mm以上、または記録がない場合は `blow_count` のまま）
- 貫入量がごく小さいと換算値が極端に大きくなる（最大で数千〜1万超）。平均や補間に使う前に `least(n_value_converted, 100)` などで上限を設けること
- `blow_count` が NULL の行は、XML の値を数値として読めなかったもの

```sql
-- 地点ごとに「換算N値が50以上になる最初の深さ」（支持層の目安）を求める
SELECT borehole_id, min(depth_m) AS bearing_depth_m
FROM read_parquet('${BASE_URL}/spt/spt.parquet')
WHERE n_value_converted >= 50
GROUP BY borehole_id;
```
