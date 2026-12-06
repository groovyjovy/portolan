## 結合のしかた

位置（geometry）を持つのは `boreholes` コレクションだけ。
各コレクションは **`borehole_id`** 列で結合する。

**地点（boreholes）と borehole_id で結合し、深さ10mの土質を地図用に取り出す**（DuckDB）

```sql
INSTALL spatial; LOAD spatial;
SELECT b.borehole_id, b.geometry, l.soil_name, l.soil_code, l.soil_code_legacy
FROM read_parquet('${BASE_URL}/layers/layers.parquet') l
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE 10 >= l.depth_top_m AND 10 < l.depth_bottom_m;
```
