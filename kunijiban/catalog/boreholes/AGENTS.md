# AGENTS.md — ボーリング地点（boreholes）

カタログ全体の説明・座標の注意はルートの `../AGENTS.md` を先に読むこと。

## 内容

1行 = ボーリング1本。`borehole_id` が主キーで、`layers` / `spt` / `water_levels` の外部キーになる。

- 形式: GeoParquet 2.0（ジオメトリは Parquet の GEOMETRY 型、bbox の covering 列つき）、Point、CRS は EPSG:6668（JGD2011）、zstd 圧縮
- 行は Hilbert 曲線の順に並び、row group（3万行）ごとに `geometry_bbox` の min/max 統計がある
- `geometry_bbox.xmin/ymin` で範囲を指定すると、該当する row group だけを読む。bbox は float で、点を必ず含むように外側へ丸めてあるので、点でも xmin と xmax は float の最小単位ほどずれることがある
- 地図に表示するための `boreholes.pmtiles`（ベクタータイル、ズーム0〜11）も置いている。持っている列は borehole_id・borehole_name・survey_name・survey_year・total_depth_m・ground_level_m だけで、低いズームでは点が間引かれるので、分析には使わず GeoParquet を使うこと

## よく使う絞り込み

```sql
-- 範囲（経度・緯度）で絞る。ST_Intersects より bbox 列の比較のほうが読み込みが少ない
SELECT * FROM read_parquet('${BASE_URL}/boreholes/boreholes.parquet')
WHERE geometry_bbox.xmin BETWEEN 135.48 AND 135.52
  AND geometry_bbox.ymin BETWEEN 34.68 AND 34.71;

-- 地点から半径2km（羽田空港）。距離関数は既定で［緯度, 経度］の順に読むので、先に geometry_always_xy を true にする
INSTALL spatial; LOAD spatial;
SET geometry_always_xy = true;
SELECT borehole_id, borehole_name, total_depth_m, survey_year
FROM read_parquet('${BASE_URL}/boreholes/boreholes.parquet')
WHERE geometry_bbox.xmin BETWEEN 139.757 AND 139.803 AND geometry_bbox.ymin BETWEEN 35.531 AND 35.568
  AND ST_Distance_Sphere(geometry, ST_Point(139.7798, 35.5494)) <= 2000;

-- 3次メッシュごとの本数（1次メッシュ 5339 = 東京周辺）
SELECT mesh3_code, count(*) AS n
FROM read_parquet('${BASE_URL}/boreholes/boreholes.parquet')
WHERE starts_with(mesh3_code, '5339')
GROUP BY mesh3_code ORDER BY n DESC LIMIT 10;

-- 深いボーリングだけ
SELECT borehole_id, borehole_name, total_depth_m
FROM read_parquet('${BASE_URL}/boreholes/boreholes.parquet')
WHERE total_depth_m >= 50;
```

## 列の補足

- `borehole_id`: KuniJiban の今の ID（9桁の数字の文字列）。数値として扱わないこと。元の XML は `https://www.kunijiban.pwri.go.jp/viewer/refer/?data=boring&type=xml&id=<borehole_id>`
- `kunijiban_code` / `kunijiban_source_code`: KuniJiban の検索 API が返す code と source_code をそのまま載せたもの（意味は KuniJiban が公開しておらず、値の傾向から読み取ったもの）。
  `kunijiban_code` は「登録の単位-通し番号」で、`B4KJ` ＋年は一括取り込み、`NGIC` ＋年は調査ごとの登録とみられる。
  KuniJiban の検索（`https://www.kunijiban.pwri.go.jp/viewer/server/search.php?soiltest_result=0&bbox=57.598333%2C109.544722%2C1.933333%2C163.806111&codes=<kunijiban_code>&page=1`）でそのレコードを引ける
- `bed_version`: 元の BED XML のバージョン。古いもの（2.10以前）は項目が少ない
- `lon` / `lat`: geometry と同じ座標。旧日本測地系の点だけ TKY2JGD で変換済み。地震補正はなし
- `mesh3_code`: 3次メッシュ（約1km四方）の8桁コード（文字列）。`lon` / `lat` から計算したもので、XML に書かれたメッシュコードではない。
  1次メッシュは `left(mesh3_code, 4)`、2次メッシュは `left(mesh3_code, 6)`。e-Stat の地域メッシュ統計（`KEY_CODE`）などと空間関数なしで結合できる
- `source_lon` / `source_lat` / `source_datum_code` / `source_datum`: XML に書かれたままの座標と測地系（tokyo / jgd2000 / jgd2011 / unknown）
- `ground_level_m`: 孔口標高（m）。不明を表す 9999.99 や -999 は NULL にしてある。孔口標高が空か数として読めない（「不明」「H=66.64」など）ボーリング（約750本）も NULL
- `total_depth_m`: 総掘進長（m）
- `boring_angle_deg`: 鉛直下向きが 0°。約3,800本が斜めボーリングで、その場合 深度≠鉛直距離
- `organization` / `project_name` / `survey_name`: 発注機関・事業名・調査名（原文）
- `survey_company`: 調査会社名（原文）。技術者の氏名・資格の登録番号・電話番号は個人の情報なので含めていない
- `survey_purpose` / `survey_target`: 調査目的（道路・河川など）と調査対象（構造物基礎・盛土など）。
  BED の版でコード表が少し違うので、版ごとの表でラベルに直してある。表にないコード（約0.5%）はラベルが NULL で、コードは `*_code` に残っている
- `survey_year`: いつのボーリングかを知るにはこれを使う。調査期間の終了日は約3割が「1990-08」「1971-11-00」のように日まで書かれておらず
  （すべて BED Ver 2.10 の、主に1960〜2002年の調査）、`survey_end_date` は NULL になるが、`survey_year` には年が入る。
  月まで要るときは `survey_end_month`（`YYYY-MM`、日が欠けたものも含む）を使う。1950年より前の値（令和を昭和として直したような和暦の取り違えとみられる）は NULL
- `survey_address`: 調査位置の住所。BED Ver 4.00 のものにしかほぼ書かれていない（全体の約4分の1）
