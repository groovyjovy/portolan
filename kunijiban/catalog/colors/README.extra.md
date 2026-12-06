## 結合のしかた

位置（geometry）を持つのは `boreholes` コレクションだけ。
各コレクションは **`borehole_id`** 列で結合する。

**地点（boreholes）と borehole_id で結合し、深さ5mの色調を地図用に取り出す**（DuckDB）

```sql
INSTALL spatial; LOAD spatial;
SELECT b.borehole_id, b.geometry, c.color
FROM read_parquet('${BASE_URL}/colors/colors.parquet') c
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE 5 >= c.depth_top_m AND 5 < c.depth_bottom_m;
```
