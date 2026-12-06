## 結合のしかた

位置（geometry）を持つのは `boreholes` コレクションだけ。
各コレクションは **`borehole_id`** 列で結合する。

**地点（boreholes）と borehole_id で結合し、各地点の深さ10m付近の換算N値を取り出す**（DuckDB）

```sql
INSTALL spatial; LOAD spatial;
SELECT b.borehole_id, b.geometry, s.depth_m, least(s.n_value_converted, 100) AS n
FROM read_parquet('${BASE_URL}/spt/spt.parquet') s
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE s.depth_m BETWEEN 9.5 AND 10.5;
```
