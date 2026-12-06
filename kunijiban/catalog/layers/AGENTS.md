# AGENTS.md — 地層区分（layers）

カタログ全体の説明はルートの `../AGENTS.md` を先に読むこと。

## 内容

1行 = 1本のボーリングの1層。位置は持たない。`boreholes` と `borehole_id` で結合する。
行は `borehole_id` → `layer_no` の順に並んでいる。

## 土質の扱い（最重要）

- `soil_name` は XML の「土質名」の原文。自由記述で約1.9万種あり（例: 礫混じり砂 / 礫混り砂 / 礫まじり砂）、そのままでは集計できない
- **版をまたいで使える統一の土質キーはない。** 土質名からコードを推定することはしておらず、XML に書かれたコードだけを載せている
- `soil_code` は Ver 3.00 / 4.00 の XML に書かれた **9桁の岩石・土コード（JIS A 0205/0206 系）**。岩石・土コードのうち「岩石」の欄の値
  （1層に複数あるときは最初のもの）で、両版の層の約88%にある。残りは NULL で、その多くは岩相や変成岩岩石の欄にだけコードが書かれた層
- `soil_code = '999999999'` は、記入者が「コード表にない岩石・土」としたもの（約1.5万層）
- `soil_code_legacy` は Ver 2.00 / 2.01 / 2.10 の XML に書かれた **5桁の分類コード**（分類コード1）。`soil_code` とは別の体系で、
  公式の対応表もない（例: 砂は 02100、シルトは 03100）。ほぼすべての層にあるが、5桁でない値もわずかにある
- Ver 1.10 の層にはどちらもない。1.10 の XML には記号の欄がなく、`symbol` には5桁の地質コードが入っている（2.xx の分類コードとも別の体系）
- 版をまたいで土質で絞るときは `soil_name` を部分一致で扱う（例: `contains(soil_name, '粘土')`）。表記揺れによる取りこぼしと、
  「粘土混じり砂」のような別の土質の混入に注意する
- `symbol`（柱状図記号）は仕様上自由に付けてよいため、統一キーとして使ってはいけない

## 深度

- `depth_top_m` / `depth_bottom_m` は孔口からの深さ（m）。標高は `boreholes.ground_level_m - depth`
- 斜めボーリング（`boreholes.boring_angle_deg` ≠ 0）では深度は孔に沿った長さ

```sql
-- 地表から 5m までに粘土の層（土質名に「粘土」を含む）がある地点の数を、発注機関ごとに数える
SELECT b.organization, count(DISTINCT l.borehole_id) AS n
FROM read_parquet('${BASE_URL}/layers/layers.parquet') l
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE contains(l.soil_name, '粘土') AND l.depth_top_m < 5
GROUP BY ALL ORDER BY n DESC;
```
