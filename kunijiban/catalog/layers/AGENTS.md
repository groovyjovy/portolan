# AGENTS.md — 地層区分（layers）

カタログ全体の説明はルートの `../AGENTS.md` を先に読むこと。

## 内容

1行 = 1本のボーリングの1層。位置は持たない。`boreholes` と `borehole_id` で結合する。
行は `borehole_id` → `layer_no` の順に並んでいる。

## 土質の扱い（最重要）

- `soil_name` は XML の「土質名」の原文。自由記述で約1.9万種あり（例: 礫混じり砂 / 礫混り砂 / 礫まじり砂）、そのままでは集計できない
- `soil_code` は、土質名（Ver 2.xx は5桁分類コードも併用）から解決した **9桁の岩石・土コード（JIS A 0205/0206 系）**。約680種に集約される。比較・集計・色分けにはこれを使う
- `soil_code = '999999999'` は解決できなかったもの（約1.9万層）
- `soil_category` は soil_code をさらに粗くまとめた区分（砂質土・粘性土・礫質土・人工地盤・堆積岩 など15種）。凡例や大まかな集計向け
- `soil_code` / `soil_category` は辞書による自動解決の結果で、誤りを含みうる。疑わしいときは `soil_name` の原文を確認する
- `symbol`（柱状図記号）は仕様上自由に付けてよいため、統一キーとして使ってはいけない

## 深度

- `depth_top_m` / `depth_bottom_m` は孔口からの深さ（m）。標高は `boreholes.ground_level_m - depth`
- 斜めボーリング（`boreholes.boring_angle_deg` ≠ 0）では深度は孔に沿った長さ

```sql
-- 地表から 5m までに軟らかい粘性土がある地点の数を、発注機関ごとに数える
SELECT b.organization, count(DISTINCT l.borehole_id) AS n
FROM read_parquet('${BASE_URL}/layers/layers.parquet') l
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE l.soil_category = '粘性土' AND l.depth_top_m < 5
GROUP BY ALL ORDER BY n DESC;
```
