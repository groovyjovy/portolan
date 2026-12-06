//! 9つの表の行と、Parquet への書き出し。

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::builder::{ListBuilder, StringBuilder};
use arrow_array::{Array, ArrayRef, Float64Array, Int32Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;

/// XML に記載された測地系
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Datum {
    Tokyo,
    Jgd2000,
    Jgd2011,
    Unknown,
}

impl Datum {
    /// BED の測地系コード（"0"/"00", "1"/"01", "2"/"02"）を解釈する。空欄や "-1" は Unknown
    pub fn from_code(code: Option<&str>) -> Self {
        let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) else {
            return Datum::Unknown;
        };
        match code.trim_start_matches('0') {
            "" => Datum::Tokyo,
            "1" => Datum::Jgd2000,
            "2" => Datum::Jgd2011,
            _ => Datum::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Datum::Tokyo => "tokyo",
            Datum::Jgd2000 => "jgd2000",
            Datum::Jgd2011 => "jgd2011",
            Datum::Unknown => "unknown",
        }
    }
}

pub struct BoreholeRow {
    pub borehole_id: String,
    pub bed_version: Option<String>,
    pub borehole_name: String,
    pub survey_name: String,
    pub project_name: String,
    pub organization: String,
    pub lon: f64,
    pub lat: f64,
    pub source_lon: Option<f64>,
    pub source_lat: Option<f64>,
    pub source_datum_code: Option<String>,
    pub source_datum: Datum,
    /// 孔口標高。書かれていない・数として読めないものは None
    pub ground_level: Option<f64>,
    pub total_depth: f64,
    pub boring_angle: Option<f64>,
    pub boring_azimuth: Option<f64>,
}

pub struct LayerRow {
    pub borehole_id: String,
    pub layer_no: i32,
    pub depth_top: f64,
    pub depth_bottom: f64,
    pub soil_name: String,
    pub symbol: String,
    /// 9桁の岩石・土コード（Ver 3.00 / 4.00 の XML に書かれたもの）
    pub soil_code: Option<String>,
    /// 5桁の分類コード（Ver 2.00 / 2.01 / 2.10 の XML に書かれたもの）
    pub soil_code_legacy: Option<String>,
}

pub struct SptRow {
    pub borehole_id: String,
    pub depth: f64,
    pub blow_count: Option<i32>,
    pub penetration_mm: Option<f64>,
    pub n_value_converted: Option<f64>,
}

pub struct WaterLevelRow {
    pub borehole_id: String,
    pub depth: f64,
    pub measurement_date: Option<String>,
    pub drilling_status_code: Option<String>,
    pub drilling_status: Option<String>,
    pub remarks: Option<String>,
}

pub struct SurveyRow {
    pub borehole_id: String,
    pub survey_company: Option<String>,
    pub survey_purpose_code: Option<String>,
    pub survey_purpose: Option<&'static str>,
    pub survey_target_code: Option<String>,
    pub survey_target: Option<&'static str>,
    pub survey_address: Option<String>,
    pub survey_start_date_raw: Option<String>,
    pub survey_end_date_raw: Option<String>,
}

pub struct ColorRow {
    pub borehole_id: String,
    pub depth_top: f64,
    pub depth_bottom: Option<f64>,
    pub color: String,
}

pub struct DescriptionRow {
    pub borehole_id: String,
    pub depth_top: Option<f64>,
    pub depth_bottom: Option<f64>,
    pub description: String,
}

pub struct DensityConsistencyRow {
    pub borehole_id: String,
    pub depth_top: f64,
    pub depth_bottom: Option<f64>,
    pub relative_density_code: Option<String>,
    pub relative_density: Option<String>,
    pub relative_consistency_code: Option<String>,
    pub relative_consistency: Option<String>,
}

pub struct SampleRow {
    pub borehole_id: String,
    pub sample_no: Option<String>,
    pub depth_top: Option<f64>,
    pub depth_bottom: Option<f64>,
    pub method_code: Option<String>,
    pub method: Option<&'static str>,
    pub method_text: Option<String>,
    pub tests: Vec<String>,
}

#[derive(Default)]
pub struct Tables {
    pub boreholes: Vec<BoreholeRow>,
    pub layers: Vec<LayerRow>,
    pub spt: Vec<SptRow>,
    pub water_levels: Vec<WaterLevelRow>,
    pub survey: Vec<SurveyRow>,
    pub colors: Vec<ColorRow>,
    pub descriptions: Vec<DescriptionRow>,
    pub density_consistency: Vec<DensityConsistencyRow>,
    pub samples: Vec<SampleRow>,
}

impl Tables {
    pub fn append(&mut self, t: Tables) {
        self.boreholes.extend(t.boreholes);
        self.layers.extend(t.layers);
        self.spt.extend(t.spt);
        self.water_levels.extend(t.water_levels);
        self.survey.extend(t.survey);
        self.colors.extend(t.colors);
        self.descriptions.extend(t.descriptions);
        self.density_consistency.extend(t.density_consistency);
        self.samples.extend(t.samples);
    }
}

type Column = (Field, ArrayRef);

pub fn utf8<'a>(
    name: &str,
    nullable: bool,
    values: impl Iterator<Item = Option<&'a str>>,
) -> Column {
    (
        Field::new(name, DataType::Utf8, nullable),
        Arc::new(StringArray::from_iter(values)),
    )
}

pub fn f64_col(name: &str, nullable: bool, values: impl Iterator<Item = Option<f64>>) -> Column {
    (
        Field::new(name, DataType::Float64, nullable),
        Arc::new(Float64Array::from_iter(values)),
    )
}

pub fn i32_col(name: &str, nullable: bool, values: impl Iterator<Item = Option<i32>>) -> Column {
    (
        Field::new(name, DataType::Int32, nullable),
        Arc::new(Int32Array::from_iter(values)),
    )
}

/// 文字列のリストの列（空のリストは NULL ではなく空のまま）
pub fn utf8_list_col<'a>(name: &str, values: impl Iterator<Item = &'a [String]>) -> Column {
    let mut builder = ListBuilder::new(StringBuilder::new());
    for list in values {
        for v in list {
            builder.values().append_value(v);
        }
        builder.append(true);
    }
    let array = builder.finish();
    (
        Field::new(name, array.data_type().clone(), false),
        Arc::new(array),
    )
}

/// 列のリストから Parquet ファイル（zstd 圧縮）を書き出す
pub fn write_parquet(path: &Path, columns: Vec<Column>) -> Result<(), Box<dyn std::error::Error>> {
    let (fields, arrays): (Vec<_>, Vec<_>) = columns.into_iter().unzip();
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(schema.clone(), arrays)?;
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::try_new(9)?))
        .build();
    let mut writer = ArrowWriter::try_new(File::create(path)?, schema, Some(props))?;
    writer.write(&batch)?;
    writer.close()?;
    Ok(())
}

pub fn write_tables(t: &Tables, dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let b = &t.boreholes;
    write_parquet(
        &dir.join("boreholes.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                b.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            utf8(
                "bed_version",
                true,
                b.iter().map(|r| r.bed_version.as_deref()),
            ),
            utf8(
                "borehole_name",
                true,
                b.iter().map(|r| Some(r.borehole_name.as_str())),
            ),
            utf8(
                "survey_name",
                true,
                b.iter().map(|r| Some(r.survey_name.as_str())),
            ),
            utf8(
                "project_name",
                true,
                b.iter().map(|r| Some(r.project_name.as_str())),
            ),
            utf8(
                "organization",
                true,
                b.iter().map(|r| Some(r.organization.as_str())),
            ),
            f64_col("lon", false, b.iter().map(|r| Some(r.lon))),
            f64_col("lat", false, b.iter().map(|r| Some(r.lat))),
            f64_col("source_lon", true, b.iter().map(|r| r.source_lon)),
            f64_col("source_lat", true, b.iter().map(|r| r.source_lat)),
            utf8(
                "source_datum_code",
                true,
                b.iter().map(|r| r.source_datum_code.as_deref()),
            ),
            utf8(
                "source_datum",
                false,
                b.iter().map(|r| Some(r.source_datum.label())),
            ),
            f64_col("ground_level_m", true, b.iter().map(|r| r.ground_level)),
            f64_col("total_depth_m", true, b.iter().map(|r| Some(r.total_depth))),
            f64_col("boring_angle_deg", true, b.iter().map(|r| r.boring_angle)),
            f64_col(
                "boring_azimuth_deg",
                true,
                b.iter().map(|r| r.boring_azimuth),
            ),
        ],
    )?;

    let l = &t.layers;
    write_parquet(
        &dir.join("layers.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                l.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            i32_col("layer_no", false, l.iter().map(|r| Some(r.layer_no))),
            f64_col("depth_top_m", false, l.iter().map(|r| Some(r.depth_top))),
            f64_col(
                "depth_bottom_m",
                false,
                l.iter().map(|r| Some(r.depth_bottom)),
            ),
            utf8(
                "soil_name",
                true,
                l.iter().map(|r| Some(r.soil_name.as_str())),
            ),
            utf8("symbol", true, l.iter().map(|r| Some(r.symbol.as_str()))),
            utf8("soil_code", true, l.iter().map(|r| r.soil_code.as_deref())),
            utf8(
                "soil_code_legacy",
                true,
                l.iter().map(|r| r.soil_code_legacy.as_deref()),
            ),
        ],
    )?;

    let s = &t.spt;
    write_parquet(
        &dir.join("spt.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                s.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            f64_col("depth_m", false, s.iter().map(|r| Some(r.depth))),
            i32_col("blow_count", true, s.iter().map(|r| r.blow_count)),
            f64_col("penetration_mm", true, s.iter().map(|r| r.penetration_mm)),
            f64_col(
                "n_value_converted",
                true,
                s.iter().map(|r| r.n_value_converted),
            ),
        ],
    )?;

    let w = &t.water_levels;
    write_parquet(
        &dir.join("water_levels.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                w.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            f64_col("depth_m", false, w.iter().map(|r| Some(r.depth))),
            utf8(
                "measurement_date",
                true,
                w.iter().map(|r| r.measurement_date.as_deref()),
            ),
            utf8(
                "drilling_status_code",
                true,
                w.iter().map(|r| r.drilling_status_code.as_deref()),
            ),
            utf8(
                "drilling_status",
                true,
                w.iter().map(|r| r.drilling_status.as_deref()),
            ),
            utf8("remarks", true, w.iter().map(|r| r.remarks.as_deref())),
        ],
    )?;

    let v = &t.survey;
    write_parquet(
        &dir.join("survey.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                v.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            utf8(
                "survey_company",
                true,
                v.iter().map(|r| r.survey_company.as_deref()),
            ),
            utf8(
                "survey_purpose_code",
                true,
                v.iter().map(|r| r.survey_purpose_code.as_deref()),
            ),
            utf8("survey_purpose", true, v.iter().map(|r| r.survey_purpose)),
            utf8(
                "survey_target_code",
                true,
                v.iter().map(|r| r.survey_target_code.as_deref()),
            ),
            utf8("survey_target", true, v.iter().map(|r| r.survey_target)),
            utf8(
                "survey_address",
                true,
                v.iter().map(|r| r.survey_address.as_deref()),
            ),
            utf8(
                "survey_start_date_raw",
                true,
                v.iter().map(|r| r.survey_start_date_raw.as_deref()),
            ),
            utf8(
                "survey_end_date_raw",
                true,
                v.iter().map(|r| r.survey_end_date_raw.as_deref()),
            ),
        ],
    )?;

    let c = &t.colors;
    write_parquet(
        &dir.join("colors.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                c.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            f64_col("depth_top_m", false, c.iter().map(|r| Some(r.depth_top))),
            f64_col("depth_bottom_m", true, c.iter().map(|r| r.depth_bottom)),
            utf8("color", false, c.iter().map(|r| Some(r.color.as_str()))),
        ],
    )?;

    let d = &t.descriptions;
    write_parquet(
        &dir.join("descriptions.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                d.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            f64_col("depth_top_m", true, d.iter().map(|r| r.depth_top)),
            f64_col("depth_bottom_m", true, d.iter().map(|r| r.depth_bottom)),
            utf8(
                "description",
                false,
                d.iter().map(|r| Some(r.description.as_str())),
            ),
        ],
    )?;

    let dc = &t.density_consistency;
    write_parquet(
        &dir.join("density_consistency.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                dc.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            f64_col("depth_top_m", false, dc.iter().map(|r| Some(r.depth_top))),
            f64_col("depth_bottom_m", true, dc.iter().map(|r| r.depth_bottom)),
            utf8(
                "relative_density_code",
                true,
                dc.iter().map(|r| r.relative_density_code.as_deref()),
            ),
            utf8(
                "relative_density",
                true,
                dc.iter().map(|r| r.relative_density.as_deref()),
            ),
            utf8(
                "relative_consistency_code",
                true,
                dc.iter().map(|r| r.relative_consistency_code.as_deref()),
            ),
            utf8(
                "relative_consistency",
                true,
                dc.iter().map(|r| r.relative_consistency.as_deref()),
            ),
        ],
    )?;

    let sm = &t.samples;
    write_parquet(
        &dir.join("samples.parquet"),
        vec![
            utf8(
                "borehole_id",
                false,
                sm.iter().map(|r| Some(r.borehole_id.as_str())),
            ),
            utf8("sample_no", true, sm.iter().map(|r| r.sample_no.as_deref())),
            f64_col("depth_top_m", true, sm.iter().map(|r| r.depth_top)),
            f64_col("depth_bottom_m", true, sm.iter().map(|r| r.depth_bottom)),
            utf8(
                "method_code",
                true,
                sm.iter().map(|r| r.method_code.as_deref()),
            ),
            utf8("method", true, sm.iter().map(|r| r.method)),
            utf8(
                "method_text",
                true,
                sm.iter().map(|r| r.method_text.as_deref()),
            ),
            utf8_list_col("tests", sm.iter().map(|r| r.tests.as_slice())),
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

    #[test]
    fn test_datum_from_code() {
        assert_eq!(Datum::from_code(Some("00")), Datum::Tokyo);
        assert_eq!(Datum::from_code(Some("0")), Datum::Tokyo);
        assert_eq!(Datum::from_code(Some("01")), Datum::Jgd2000);
        assert_eq!(Datum::from_code(Some("1")), Datum::Jgd2000);
        assert_eq!(Datum::from_code(Some(" 02 ")), Datum::Jgd2011);
        assert_eq!(Datum::from_code(Some("")), Datum::Unknown);
        assert_eq!(Datum::from_code(Some("-1")), Datum::Unknown);
        assert_eq!(Datum::from_code(None), Datum::Unknown);
    }

    #[test]
    fn test_write_parquet_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.parquet");
        let tests = [vec!["粒度".to_string(), "含水比".to_string()], vec![]];
        write_parquet(
            &path,
            vec![
                utf8("id", false, ["a", "b"].into_iter().map(Some)),
                i32_col("n", true, [Some(1), None].into_iter()),
                utf8_list_col("tests", tests.iter().map(Vec::as_slice)),
            ],
        )
        .unwrap();
        let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(&path).unwrap())
            .unwrap()
            .build()
            .unwrap();
        let batches: Vec<_> = reader.map(|b| b.unwrap()).collect();
        assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 2);
        // 試験名のない行も NULL ではなく空のリスト
        assert_eq!(batches[0].column(2).null_count(), 0);
    }
}
