## 結合のしかた

位置（geometry）を持つのは `boreholes` コレクションだけ。
各コレクションは **`borehole_id`** 列で結合する。

**地点（boreholes）と borehole_id で結合し、掘削完了後に測った水位の標高を求める**（DuckDB）

```sql
INSTALL spatial; LOAD spatial;
SELECT b.borehole_id, b.geometry, w.measurement_date,
       b.ground_level_m - w.depth_m AS water_elevation_m
FROM read_parquet('${BASE_URL}/water_levels/water_levels.parquet') w
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE w.drilling_status_code = '4' AND w.depth_m >= 0;
```
