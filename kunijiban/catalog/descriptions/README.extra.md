## 結合のしかた

位置（geometry）を持つのは `boreholes` コレクションだけ。
各コレクションは **`borehole_id`** 列で結合する。

**観察記事に「貝殻」とある区間を、地点と深さつきで取り出す**（DuckDB）

```sql
INSTALL spatial; LOAD spatial;
SELECT b.borehole_id, b.geometry, d.depth_top_m, d.depth_bottom_m, d.description
FROM read_parquet('${BASE_URL}/descriptions/descriptions.parquet') d
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE contains(d.description, '貝殻');
```
