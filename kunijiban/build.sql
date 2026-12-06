-- borehole-db-maker と extract_bed.py の出力（staging/）を、公開用の表に整える。
-- 実行: duckdb -c ".read kunijiban/build.sql"（リポジトリのルートから）
--
-- 出力:
--   data/kunijiban/build/boreholes_sorted.parquet  地点（Hilbert順。build.sh で GDAL が GeoParquet 1.1 に仕上げる）
--   data/kunijiban/catalog/layers/layers.parquet
--   data/kunijiban/catalog/spt/spt.parquet
--   data/kunijiban/catalog/water_levels/water_levels.parquet
--   data/kunijiban/catalog/colors/colors.parquet
--   data/kunijiban/catalog/descriptions/descriptions.parquet
--   data/kunijiban/catalog/density_consistency/density_consistency.parquet
--   data/kunijiban/catalog/samples/samples.parquet

LOAD spatial;

SET VARIABLE staging = 'data/kunijiban/staging';
SET VARIABLE catalog = 'data/kunijiban/catalog';

-- 調査情報（extract_bed.py）。日付は「年-月-日」として読めて、1950年〜実行日に収まるものだけを日付にする
-- （1950年より前は、令和を昭和として西暦に直したような和暦の取り違えとみられるものばかりなので外す）
CREATE TEMP TABLE survey AS
WITH raw AS (
    SELECT *,
        try_strptime(survey_start_date_raw, '%Y-%m-%d')::DATE AS s,
        try_strptime(survey_end_date_raw, '%Y-%m-%d')::DATE AS e,
        -- 年月だけ（1990-08）や日が 00（1971-11-00）のものも、月までは読める
        try_strptime(regexp_extract(survey_start_date_raw, '^\d{4}-\d{1,2}'), '%Y-%m')::DATE AS sm,
        try_strptime(regexp_extract(survey_end_date_raw, '^\d{4}-\d{1,2}'), '%Y-%m')::DATE AS em,
        try_cast(left(survey_start_date_raw, 4) AS INTEGER) AS sy,
        try_cast(left(survey_end_date_raw, 4) AS INTEGER) AS ey
    FROM read_json(getvariable('staging') || '/survey.jsonl', format = 'newline_delimited', columns = {
        borehole_id: 'VARCHAR', survey_company: 'VARCHAR',
        survey_purpose_code: 'VARCHAR', survey_purpose: 'VARCHAR',
        survey_target_code: 'VARCHAR', survey_target: 'VARCHAR', survey_address: 'VARCHAR',
        survey_start_date_raw: 'VARCHAR', survey_end_date_raw: 'VARCHAR'})
)
SELECT
    borehole_id, survey_company, survey_purpose_code, survey_purpose, survey_target_code, survey_target, survey_address,
    CASE WHEN s BETWEEN DATE '1950-01-01' AND current_date THEN s END AS survey_start_date,
    CASE WHEN e BETWEEN DATE '1950-01-01' AND current_date THEN e END AS survey_end_date,
    CASE WHEN sm BETWEEN DATE '1950-01-01' AND current_date THEN strftime(sm, '%Y-%m') END AS survey_start_month,
    CASE WHEN em BETWEEN DATE '1950-01-01' AND current_date THEN strftime(em, '%Y-%m') END AS survey_end_month,
    -- 「1990-08」のように日がないものも多いので、年は原文の先頭4桁から取る（終了を優先）
    CASE WHEN ey BETWEEN 1950 AND year(current_date) THEN ey
         WHEN sy BETWEEN 1950 AND year(current_date) THEN sy END AS survey_year,
    survey_start_date_raw, survey_end_date_raw
FROM raw;

-- KuniJiban の一覧（list_records.py の records.csv。build.sh が staging/listing.csv に写す）
CREATE TEMP TABLE listing AS
SELECT id AS borehole_id, nullif(trim(code), '') AS kunijiban_code, nullif(trim(source_code), '') AS kunijiban_source_code
FROM read_csv(getvariable('staging') || '/listing.csv', header = true, all_varchar = true);

-- 地点 ---------------------------------------------------------------
CREATE TEMP TABLE boreholes AS
SELECT
    borehole_id,
    kunijiban_code,
    kunijiban_source_code,
    bed_version,
    nullif(trim(borehole_name), '') AS borehole_name,
    nullif(trim(survey_name), '') AS survey_name,
    nullif(trim(project_name), '') AS project_name,
    nullif(trim(organization), '') AS organization,
    survey.* EXCLUDE (borehole_id),
    lon,
    lat,
    -- 3次メッシュ（JIS X 0410、緯度30秒×経度45秒）。1次・2次は先頭4桁・6桁
    CASE WHEN lat > 0 AND lon > 100 THEN
        printf('%02d%02d%d%d%d%d',
            floor(lat * 120)::INT // 80, floor((lon - 100) * 80)::INT // 80,
            floor(lat * 120)::INT % 80 // 10, floor((lon - 100) * 80)::INT % 80 // 10,
            floor(lat * 120)::INT % 10, floor((lon - 100) * 80)::INT % 10)
    END AS mesh3_code,
    source_lon,
    source_lat,
    nullif(trim(source_datum_code), '') AS source_datum_code,
    source_datum,
    -- 9999.99 や -999 は「不明」の意味で入っている
    CASE WHEN ground_level_m > -999 AND ground_level_m < 9999 THEN ground_level_m END AS ground_level_m,
    CASE WHEN total_depth_m > 0 THEN total_depth_m END AS total_depth_m,
    boring_angle_deg,
    boring_azimuth_deg,
    ST_SetCRS(ST_Point(lon, lat), 'EPSG:6668') AS geometry
FROM read_parquet(getvariable('staging') || '/boreholes.parquet')
LEFT JOIN survey USING (borehole_id)
LEFT JOIN listing USING (borehole_id);

COPY (
    SELECT * FROM boreholes
    ORDER BY ST_Hilbert(geometry, ST_Extent(ST_MakeEnvelope(122, 20, 154, 46)))
) TO 'data/kunijiban/build/boreholes_sorted.parquet' (FORMAT parquet, COMPRESSION zstd);

-- 地層 ---------------------------------------------------------------
COPY (
    SELECT
        borehole_id,
        layer_no,
        depth_top_m,
        depth_bottom_m,
        nullif(trim(soil_name), '') AS soil_name,
        nullif(trim(symbol), '') AS symbol,
        soil_code,
        soil_category
    FROM read_parquet(getvariable('staging') || '/layers.parquet')
    ORDER BY borehole_id, layer_no
) TO 'data/kunijiban/catalog/layers/layers.parquet' (FORMAT parquet, COMPRESSION zstd);

-- 標準貫入試験 ---------------------------------------------------------
COPY (
    SELECT borehole_id, depth_m, blow_count, penetration_mm, n_value_converted
    FROM read_parquet(getvariable('staging') || '/spt.parquet')
    ORDER BY borehole_id, depth_m
) TO 'data/kunijiban/catalog/spt/spt.parquet' (FORMAT parquet, COMPRESSION zstd);

-- 孔内水位 -------------------------------------------------------------
COPY (
    WITH parsed AS (
        SELECT
            *,
            coalesce(
                try_strptime(measurement_date, '%Y-%m-%d'),
                try_strptime(measurement_date, '%Y/%m/%d')
            )::DATE AS d
        FROM read_parquet(getvariable('staging') || '/water_levels.parquet')
    )
    SELECT
        borehole_id,
        depth_m,
        -- 年が明らかにおかしいもの（0000年・未来の日付・和暦の取り違えとみられる1950年より前）は日付として扱わない
        CASE WHEN d BETWEEN DATE '1950-01-01' AND current_date THEN d END AS measurement_date,
        nullif(trim(measurement_date), '') AS measurement_date_raw,
        nullif(trim(drilling_status_code), '') AS drilling_status_code,
        -- 文言は XML に書かれていないことが多い（約9割）。そのときはコードから埋める。
        -- 掘削（削孔）状況コードは Ver 2.10 〜 4.00 で同じ（Ver 1.10 にはこの項目がない）
        coalesce(nullif(trim(drilling_status), ''), CASE trim(drilling_status_code)
            WHEN '1' THEN '作業開始時' WHEN '2' THEN '作業中' WHEN '3' THEN '作業終了時'
            WHEN '4' THEN '掘削完了後' WHEN '9' THEN 'その他(不明含む)' END) AS drilling_status,
        nullif(trim(remarks), '') AS remarks
    FROM parsed
    ORDER BY borehole_id, depth_m
) TO 'data/kunijiban/catalog/water_levels/water_levels.parquet' (FORMAT parquet, COMPRESSION zstd);

-- 柱状図の記述（extract_bed.py）--------------------------------------------
-- XML を解釈できず boreholes にないボーリングの行は外す（結合先のない行を作らない）
-- 色調・相対密度稠度の上端は、XML に下端しか書かれていないため1つ前の区間の下端（最初は 0）

COPY (
    SELECT * FROM read_json(getvariable('staging') || '/colors.jsonl', format = 'newline_delimited', columns = {
        borehole_id: 'VARCHAR', depth_top_m: 'DOUBLE', depth_bottom_m: 'DOUBLE', color: 'VARCHAR'})
    WHERE borehole_id IN (SELECT borehole_id FROM boreholes)
    ORDER BY borehole_id, depth_top_m, depth_bottom_m
) TO 'data/kunijiban/catalog/colors/colors.parquet' (FORMAT parquet, COMPRESSION zstd);

COPY (
    SELECT * FROM read_json(getvariable('staging') || '/descriptions.jsonl', format = 'newline_delimited', columns = {
        borehole_id: 'VARCHAR', depth_top_m: 'DOUBLE', depth_bottom_m: 'DOUBLE', description: 'VARCHAR'})
    WHERE borehole_id IN (SELECT borehole_id FROM boreholes)
    ORDER BY borehole_id, depth_top_m, depth_bottom_m
) TO 'data/kunijiban/catalog/descriptions/descriptions.parquet' (FORMAT parquet, COMPRESSION zstd);

COPY (
    SELECT * FROM read_json(getvariable('staging') || '/density_consistency.jsonl', format = 'newline_delimited', columns = {
        borehole_id: 'VARCHAR', depth_top_m: 'DOUBLE', depth_bottom_m: 'DOUBLE',
        relative_density_code: 'VARCHAR', relative_density: 'VARCHAR',
        relative_consistency_code: 'VARCHAR', relative_consistency: 'VARCHAR'})
    WHERE borehole_id IN (SELECT borehole_id FROM boreholes)
    ORDER BY borehole_id, depth_top_m, depth_bottom_m
) TO 'data/kunijiban/catalog/density_consistency/density_consistency.parquet' (FORMAT parquet, COMPRESSION zstd);

COPY (
    SELECT * FROM read_json(getvariable('staging') || '/samples.jsonl', format = 'newline_delimited', columns = {
        borehole_id: 'VARCHAR', sample_no: 'VARCHAR', depth_top_m: 'DOUBLE', depth_bottom_m: 'DOUBLE',
        method_code: 'VARCHAR', method: 'VARCHAR', method_text: 'VARCHAR', tests: 'VARCHAR[]'})
    WHERE borehole_id IN (SELECT borehole_id FROM boreholes)
    ORDER BY borehole_id, depth_top_m, depth_bottom_m
) TO 'data/kunijiban/catalog/samples/samples.parquet' (FORMAT parquet, COMPRESSION zstd);
