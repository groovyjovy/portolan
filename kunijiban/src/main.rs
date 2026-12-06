//! BED XML（KuniJiban のボーリング柱状図）を、ボーリングIDで結合できる4つの Parquet 表に変換する。
//!
//! - boreholes.parquet     地点（1ボーリング1行。座標は列で持つ。ジオメトリ化は build.sql で行う）
//! - layers.parquet        地層区分（1層1行）
//! - spt.parquet           標準貫入試験（1試験1行）
//! - water_levels.parquet  孔内水位（1測定1行）
//!
//! 座標は旧日本測地系のみ TKY2JGD で JGD2000 に変換し、地震による地殻変動の補正（PatchJGD）はかけない。
//! XML に書かれた座標と測地系コードは source_* 列にそのまま残す。

use std::fs::{self, File};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use arrow_array::{ArrayRef, Float64Array, Int32Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use clap::Parser;
use nusamai_geological::borehole::Borehole;
use nusamai_geological::BoringParser;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use rayon::prelude::*;

#[derive(Parser)]
#[command(name = "borehole-db-maker")]
#[command(about = "Convert BED XML borehole data to Parquet tables")]
struct Cli {
    /// 入力ディレクトリ（BED XMLファイルを含む）。複数指定可
    #[arg(short, long, required = true, action = clap::ArgAction::Append)]
    input: Vec<String>,

    /// 出力ディレクトリ（4つの .parquet を書き出す）
    #[arg(short, long, default_value = ".")]
    output_dir: String,

    /// TKY2JGD.par を含むディレクトリ。patch_files/ を置かないことで地震補正をかけない
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/params"))]
    params_dir: String,

    /// 詳細出力
    #[arg(short, long)]
    verbose: bool,
}

/// XML に記載された測地系
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Datum {
    Tokyo,
    Jgd2000,
    Jgd2011,
    Unknown,
}

impl Datum {
    /// BED の測地系コード（"0"/"00", "1"/"01", "2"/"02"）を解釈する。空欄や "-1" は Unknown
    fn from_code(code: Option<&str>) -> Self {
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

    fn label(self) -> &'static str {
        match self {
            Datum::Tokyo => "tokyo",
            Datum::Jgd2000 => "jgd2000",
            Datum::Jgd2011 => "jgd2011",
            Datum::Unknown => "unknown",
        }
    }
}

struct BoreholeRow {
    borehole_id: String,
    bed_version: Option<String>,
    borehole_name: String,
    survey_name: String,
    project_name: String,
    organization: String,
    lon: f64,
    lat: f64,
    source_lon: Option<f64>,
    source_lat: Option<f64>,
    source_datum_code: Option<String>,
    source_datum: Datum,
    ground_level: f64,
    total_depth: f64,
    boring_angle: Option<f64>,
    boring_azimuth: Option<f64>,
}

struct LayerRow {
    borehole_id: String,
    layer_no: i32,
    depth_top: f64,
    depth_bottom: f64,
    soil_name: String,
    symbol: String,
    soil_code: String,
    soil_category: String,
}

struct SptRow {
    borehole_id: String,
    depth: f64,
    blow_count: Option<i32>,
    penetration_mm: Option<f64>,
    n_value_converted: Option<f64>,
}

struct WaterLevelRow {
    borehole_id: String,
    depth: f64,
    measurement_date: Option<String>,
    drilling_status_code: Option<String>,
    drilling_status: Option<String>,
    remarks: Option<String>,
}

#[derive(Default)]
struct Tables {
    boreholes: Vec<BoreholeRow>,
    layers: Vec<LayerRow>,
    spt: Vec<SptRow>,
    water_levels: Vec<WaterLevelRow>,
}

/// XML の DTD_version 属性（"4.00" など）を取り出す
fn dtd_version(xml: &str) -> Option<String> {
    let start = xml.find("DTD_version=\"")? + "DTD_version=\"".len();
    let len = xml[start..].find('"')?;
    Some(xml[start..start + len].to_string())
}

/// パース済みのボーリング1本を4つの表の行に分解する
fn to_rows(borehole: Borehole, borehole_id: &str, bed_version: Option<String>) -> Tables {
    let source = borehole.location.source.as_ref();
    let source_datum_code = source.and_then(|s| s.geodetic_system.clone());
    let source_datum = Datum::from_code(source_datum_code.as_deref());
    // 測地系が不明なものは変換の根拠がないので、XML の値をそのまま使う
    let (lon, lat) = match (source_datum, source) {
        (Datum::Unknown, Some(s)) => (s.lon, s.lat),
        _ => (borehole.location.lnglat.lon, borehole.location.lnglat.lat),
    };

    let id = borehole_id.to_string();
    let layers = borehole
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| LayerRow {
            borehole_id: id.clone(),
            layer_no: i as i32 + 1,
            depth_top: l.depth_from,
            depth_bottom: l.depth_to,
            soil_name: l.soil_name.clone(),
            symbol: l.rock_code.to_string(),
            soil_code: l.soil_code.clone(),
            soil_category: l.category().label().to_string(),
        })
        .collect();
    let spt = borehole
        .n_values
        .iter()
        .map(|n| SptRow {
            borehole_id: id.clone(),
            depth: n.depth,
            blow_count: n.is_valid().then_some(n.n_value),
            penetration_mm: n.penetration_mm,
            n_value_converted: if n.is_valid() { n.converted_n_value() } else { None },
        })
        .collect();
    let water_levels = borehole
        .water_levels
        .iter()
        .map(|w| WaterLevelRow {
            borehole_id: id.clone(),
            depth: w.water_level,
            measurement_date: w.measurement_date.clone(),
            drilling_status_code: w.drilling_status_code.clone(),
            drilling_status: w.drilling_status.clone(),
            remarks: w.remarks.clone(),
        })
        .collect();

    Tables {
        boreholes: vec![BoreholeRow {
            borehole_id: id,
            bed_version,
            borehole_name: borehole.name,
            survey_name: borehole.survey_info.survey_name,
            project_name: borehole.survey_info.project_name,
            organization: borehole.survey_info.organization,
            lon,
            lat,
            source_lon: source.map(|s| s.lon),
            source_lat: source.map(|s| s.lat),
            source_datum_code,
            source_datum,
            ground_level: borehole.ground_level,
            total_depth: borehole.total_depth,
            boring_angle: borehole.survey_info.boring_angle,
            boring_azimuth: borehole.survey_info.boring_azimuth,
        }],
        layers,
        spt,
        water_levels,
    }
}

fn utf8<'a>(name: &str, nullable: bool, values: impl Iterator<Item = Option<&'a str>>) -> (Field, ArrayRef) {
    (Field::new(name, DataType::Utf8, nullable), Arc::new(StringArray::from_iter(values)))
}

fn f64_col(name: &str, nullable: bool, values: impl Iterator<Item = Option<f64>>) -> (Field, ArrayRef) {
    (Field::new(name, DataType::Float64, nullable), Arc::new(Float64Array::from_iter(values)))
}

fn i32_col(name: &str, nullable: bool, values: impl Iterator<Item = Option<i32>>) -> (Field, ArrayRef) {
    (Field::new(name, DataType::Int32, nullable), Arc::new(Int32Array::from_iter(values)))
}

/// 列のリストから Parquet ファイル（zstd 圧縮）を書き出す
fn write_parquet(path: &Path, columns: Vec<(Field, ArrayRef)>) -> Result<(), Box<dyn std::error::Error>> {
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

fn write_tables(t: &Tables, dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let b = &t.boreholes;
    write_parquet(
        &dir.join("boreholes.parquet"),
        vec![
            utf8("borehole_id", false, b.iter().map(|r| Some(r.borehole_id.as_str()))),
            utf8("bed_version", true, b.iter().map(|r| r.bed_version.as_deref())),
            utf8("borehole_name", true, b.iter().map(|r| Some(r.borehole_name.as_str()))),
            utf8("survey_name", true, b.iter().map(|r| Some(r.survey_name.as_str()))),
            utf8("project_name", true, b.iter().map(|r| Some(r.project_name.as_str()))),
            utf8("organization", true, b.iter().map(|r| Some(r.organization.as_str()))),
            f64_col("lon", false, b.iter().map(|r| Some(r.lon))),
            f64_col("lat", false, b.iter().map(|r| Some(r.lat))),
            f64_col("source_lon", true, b.iter().map(|r| r.source_lon)),
            f64_col("source_lat", true, b.iter().map(|r| r.source_lat)),
            utf8("source_datum_code", true, b.iter().map(|r| r.source_datum_code.as_deref())),
            utf8("source_datum", false, b.iter().map(|r| Some(r.source_datum.label()))),
            f64_col("ground_level_m", true, b.iter().map(|r| Some(r.ground_level))),
            f64_col("total_depth_m", true, b.iter().map(|r| Some(r.total_depth))),
            f64_col("boring_angle_deg", true, b.iter().map(|r| r.boring_angle)),
            f64_col("boring_azimuth_deg", true, b.iter().map(|r| r.boring_azimuth)),
        ],
    )?;

    let l = &t.layers;
    write_parquet(
        &dir.join("layers.parquet"),
        vec![
            utf8("borehole_id", false, l.iter().map(|r| Some(r.borehole_id.as_str()))),
            i32_col("layer_no", false, l.iter().map(|r| Some(r.layer_no))),
            f64_col("depth_top_m", false, l.iter().map(|r| Some(r.depth_top))),
            f64_col("depth_bottom_m", false, l.iter().map(|r| Some(r.depth_bottom))),
            utf8("soil_name", true, l.iter().map(|r| Some(r.soil_name.as_str()))),
            utf8("symbol", true, l.iter().map(|r| Some(r.symbol.as_str()))),
            utf8("soil_code", true, l.iter().map(|r| Some(r.soil_code.as_str()).filter(|s| !s.is_empty()))),
            utf8("soil_category", true, l.iter().map(|r| Some(r.soil_category.as_str()))),
        ],
    )?;

    let s = &t.spt;
    write_parquet(
        &dir.join("spt.parquet"),
        vec![
            utf8("borehole_id", false, s.iter().map(|r| Some(r.borehole_id.as_str()))),
            f64_col("depth_m", false, s.iter().map(|r| Some(r.depth))),
            i32_col("blow_count", true, s.iter().map(|r| r.blow_count)),
            f64_col("penetration_mm", true, s.iter().map(|r| r.penetration_mm)),
            f64_col("n_value_converted", true, s.iter().map(|r| r.n_value_converted)),
        ],
    )?;

    let w = &t.water_levels;
    write_parquet(
        &dir.join("water_levels.parquet"),
        vec![
            utf8("borehole_id", false, w.iter().map(|r| Some(r.borehole_id.as_str()))),
            f64_col("depth_m", false, w.iter().map(|r| Some(r.depth))),
            utf8("measurement_date", true, w.iter().map(|r| r.measurement_date.as_deref())),
            utf8("drilling_status_code", true, w.iter().map(|r| r.drilling_status_code.as_deref())),
            utf8("drilling_status", true, w.iter().map(|r| r.drilling_status.as_deref())),
            utf8("remarks", true, w.iter().map(|r| r.remarks.as_deref())),
        ],
    )?;
    Ok(())
}

/// 入力ディレクトリからXMLファイルパスを収集
fn collect_xml_files(dir: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let path = Path::new(dir);
    if !path.is_dir() {
        return Err(format!("{} はディレクトリではありません", dir).into());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(path)? {
        let file_path = entry?.path();
        if file_path.is_file()
            && file_path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("xml"))
            && let Some(s) = file_path.to_str()
        {
            files.push(s.to_string());
        }
    }
    files.sort();
    Ok(files)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    let mut xml_files = Vec::new();
    for input_dir in &cli.input {
        let files = collect_xml_files(input_dir)?;
        if cli.verbose {
            println!("{} 内に {} 個のXMLファイルを検出", input_dir, files.len());
        }
        xml_files.extend(files);
    }
    if xml_files.is_empty() {
        return Err("XMLファイルが見つかりません".into());
    }

    // params_dirの妥当性を事前検証（par_iter内で初回エラーを出すより早期に失敗させる）
    let params_dir = Path::new(&cli.params_dir);
    BoringParser::new(params_dir)?;

    let start = Instant::now();
    let results: Vec<_> = xml_files
        .par_iter()
        .map(|path| -> Result<Tables, Box<dyn std::error::Error + Send + Sync>> {
            let parser = BoringParser::new(params_dir)?;
            let xml = parser.load_file(path)?;
            let id = Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            let borehole = parser
                .parse_xml(&xml, &id)
                .map_err(|e| format!("{path}: {e}"))?;
            Ok(to_rows(borehole, &id, dtd_version(&xml)))
        })
        .collect();

    let mut tables = Tables::default();
    let mut errors = 0usize;
    for result in results {
        match result {
            Ok(t) => {
                tables.boreholes.extend(t.boreholes);
                tables.layers.extend(t.layers);
                tables.spt.extend(t.spt);
                tables.water_levels.extend(t.water_levels);
            }
            Err(e) => {
                errors += 1;
                if cli.verbose {
                    eprintln!("Error: {e}");
                }
            }
        }
    }
    if tables.boreholes.is_empty() {
        return Err("パースに成功したボーリングが0件です".into());
    }

    let out = Path::new(&cli.output_dir);
    fs::create_dir_all(out)?;
    write_tables(&tables, out)?;
    println!(
        "ボーリング {} 本（エラー {} 件）: 地層 {} 行, N値 {} 行, 水位 {} 行を {} に出力 ({:.1}秒)",
        tables.boreholes.len(),
        errors,
        tables.layers.len(),
        tables.spt.len(),
        tables.water_levels.len(),
        out.display(),
        start.elapsed().as_secs_f64()
    );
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
    fn test_dtd_version() {
        let xml = r#"<?xml version="1.0"?><ボーリング情報 DTD_version="4.00"><a/></ボーリング情報>"#;
        assert_eq!(dtd_version(xml).as_deref(), Some("4.00"));
        assert_eq!(dtd_version("<x/>"), None);
    }

    #[test]
    fn test_write_parquet_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.parquet");
        write_parquet(
            &path,
            vec![
                utf8("id", false, ["a", "b"].into_iter().map(Some)),
                i32_col("n", true, [Some(1), None].into_iter()),
            ],
        )
        .unwrap();
        let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(&path).unwrap())
            .unwrap()
            .build()
            .unwrap();
        let rows: usize = reader.map(|b| b.unwrap().num_rows()).sum();
        assert_eq!(rows, 2);
    }

    #[test]
    fn test_nonexistent_directory_returns_error() {
        assert!(collect_xml_files("/nonexistent/path/that/does/not/exist").is_err());
    }
}
