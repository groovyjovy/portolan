use std::fs;
use std::path::Path;
use std::time::Instant;

use clap::Parser;
use nusamai_geological::BoringParser;
use rayon::prelude::*;

/// BED XMLボーリングデータをPostgreSQL COPY用CSVに変換
#[derive(Parser)]
#[command(name = "export-csv")]
#[command(about = "Export BED XML borehole data to CSV for PostgreSQL COPY")]
struct Cli {
    /// 入力ディレクトリ（BED XMLファイルを含む）。複数指定可
    #[arg(short, long, required = true, action = clap::ArgAction::Append)]
    input: Vec<String>,

    /// 出力ディレクトリ（boreholes.csv, layers.csv を生成）
    #[arg(short, long, default_value = ".")]
    output_dir: String,

    /// 詳細出力
    #[arg(short, long)]
    verbose: bool,
}

struct BoreholeRow {
    file_id: String,
    borehole_name: String,
    survey_name: String,
    project_name: String,
    organization: String,
    ground_level: f64,
    total_depth: f64,
    water_levels: Vec<f64>,
    lon: f64,
    lat: f64,
    layers: Vec<LayerRow>,
}

struct LayerRow {
    depth_from: f64,
    depth_to: f64,
    soil_name: String,
    rock_code: String,
}

fn collect_xml_files(dir: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let path = Path::new(dir);
    if !path.is_dir() {
        return Err(format!("{} はディレクトリではありません", dir).into());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let file_path = entry.path();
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

    // XMLファイル収集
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

    let params_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("params");
    let _parser = BoringParser::new(&params_dir)?;

    // 並列パース
    let start = Instant::now();
    let results: Vec<_> = xml_files
        .par_iter()
        .map(|path| {
            let parser = BoringParser::new(&params_dir)?;
            let xml_content = parser.load_file(path)?;
            let file_id = Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            let borehole = parser.parse_xml(&xml_content, &file_id)?;

            let layers: Vec<LayerRow> = borehole
                .layers
                .iter()
                .map(|l| LayerRow {
                    depth_from: l.depth_from,
                    depth_to: l.depth_to,
                    soil_name: l.soil_name.clone(),
                    rock_code: l.rock_code.to_string(),
                })
                .collect();

            let water_levels: Vec<f64> =
                borehole.water_levels.iter().map(|w| w.water_level).collect();

            Ok(BoreholeRow {
                file_id,
                borehole_name: borehole.name,
                survey_name: borehole.survey_info.survey_name,
                project_name: borehole.survey_info.project_name,
                organization: borehole.survey_info.organization,
                ground_level: borehole.ground_level,
                total_depth: borehole.total_depth,
                water_levels,
                lon: borehole.location.lnglat.lon,
                lat: borehole.location.lnglat.lat,
                layers,
            })
        })
        .collect::<Vec<Result<BoreholeRow, Box<dyn std::error::Error + Send + Sync>>>>();

    let mut records = Vec::new();
    let mut errors = 0usize;
    for result in results {
        match result {
            Ok(record) => records.push(record),
            Err(e) => {
                errors += 1;
                if cli.verbose {
                    eprintln!("Error: {e}");
                }
            }
        }
    }

    if cli.verbose {
        println!(
            "パース完了: {} 件成功, {} 件エラー ({:.2}秒)",
            records.len(),
            errors,
            start.elapsed().as_secs_f64()
        );
    }

    // CSV出力: boreholes.csv
    let boreholes_path = Path::new(&cli.output_dir).join("boreholes.csv");
    let mut bh_writer = csv::Writer::from_path(&boreholes_path)?;
    // ヘッダ不要（COPY用）、ただしデバッグしやすいように付ける
    bh_writer.write_record(["file_id", "borehole_name", "survey_name", "project_name", "organization", "ground_level", "total_depth", "water_levels", "lon", "lat"])?;
    for r in &records {
        // PostgreSQL配列リテラル形式: {1.5,3.2} or {}
        let wl_pg = format!(
            "{{{}}}",
            r.water_levels
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        bh_writer.write_record([
            &r.file_id,
            &r.borehole_name,
            &r.survey_name,
            &r.project_name,
            &r.organization,
            &r.ground_level.to_string(),
            &r.total_depth.to_string(),
            &wl_pg,
            &r.lon.to_string(),
            &r.lat.to_string(),
        ])?;
    }
    bh_writer.flush()?;

    // CSV出力: layers.csv
    let layers_path = Path::new(&cli.output_dir).join("layers.csv");
    let mut ly_writer = csv::Writer::from_path(&layers_path)?;
    ly_writer.write_record(["file_id", "depth_from", "depth_to", "soil_name", "rock_code"])?;
    let mut total_layers = 0usize;
    for r in &records {
        for l in &r.layers {
            ly_writer.write_record([
                &r.file_id,
                &l.depth_from.to_string(),
                &l.depth_to.to_string(),
                &l.soil_name,
                &l.rock_code,
            ])?;
            total_layers += 1;
        }
    }
    ly_writer.flush()?;

    println!(
        "CSV出力完了: {} ({}件), {} ({}件)",
        boreholes_path.display(),
        records.len(),
        layers_path.display(),
        total_layers
    );

    Ok(())
}
