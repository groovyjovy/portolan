## 結合のしかた

位置（geometry）を持つのは `boreholes` コレクションだけ。
各コレクションは **`borehole_id`** 列で結合する。

**地層（layers）と深さの重なりで結合し、砂層の相対密度を見る**（DuckDB）

```sql
SELECT l.borehole_id, l.depth_top_m, l.depth_bottom_m, l.soil_name, d.relative_density
FROM read_parquet('${BASE_URL}/layers/layers.parquet') l
JOIN read_parquet('${BASE_URL}/density_consistency/density_consistency.parquet') d
  ON d.borehole_id = l.borehole_id
 AND d.depth_top_m < l.depth_bottom_m AND d.depth_bottom_m > l.depth_top_m
-- 土質名が「砂」で終わる層（細砂・シルト質砂など）
WHERE regexp_matches(l.soil_name, '砂$') AND d.relative_density IS NOT NULL
LIMIT 100;
```
