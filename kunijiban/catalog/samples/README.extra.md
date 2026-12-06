## 結合のしかた

位置（geometry）を持つのは `boreholes` コレクションだけ。
各コレクションは **`borehole_id`** 列で結合する。

**乱さない試料（シンウォール・ロータリー式）を採ったボーリングを、地点つきで数える**（DuckDB）

```sql
INSTALL spatial; LOAD spatial;
SELECT b.borehole_id, any_value(b.geometry) AS geometry, count(*) AS undisturbed_samples
FROM read_parquet('${BASE_URL}/samples/samples.parquet') s
JOIN read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b USING (borehole_id)
WHERE s.method_code IN ('200', '250', '300', '350', '400', '450', '501')
GROUP BY b.borehole_id;
```
