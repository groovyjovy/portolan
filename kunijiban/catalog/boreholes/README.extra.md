## 結合のしかた

地層・N値・孔内水位は別のコレクションにある。
各コレクションは **`borehole_id`** 列で結合する。

**地点を範囲で絞り、標準貫入試験（spt）を borehole_id で結合する**（DuckDB）

```sql
INSTALL spatial; LOAD spatial;
SELECT b.borehole_id, b.borehole_name, s.depth_m, s.blow_count, s.n_value_converted
FROM read_parquet('${BASE_URL}/boreholes/boreholes.parquet') b
JOIN read_parquet('${BASE_URL}/spt/spt.parquet') s USING (borehole_id)
WHERE b.geometry_bbox.xmin BETWEEN 139.76 AND 139.80
  AND b.geometry_bbox.ymin BETWEEN 35.53 AND 35.57
ORDER BY b.borehole_id, s.depth_m;
```

**GeoPandas で地点を読み、地層表と結合する**（Python）

```python
import geopandas as gpd
import pandas as pd
base = "${BASE_URL}"
boreholes = gpd.read_parquet(f"{base}/boreholes/boreholes.parquet")
layers = pd.read_parquet(f"{base}/layers/layers.parquet")
merged = boreholes.merge(layers, on="borehole_id")
```
