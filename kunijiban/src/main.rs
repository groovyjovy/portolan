//! BED XML（KuniJiban のボーリング柱状図）を、ボーリングIDで結合できる9つの Parquet 表に変換する。
//!
//! - boreholes.parquet            地点（1ボーリング1行。座標は列で持つ。ジオメトリ化は build.sql で行う）
//! - layers.parquet               地層区分（1層1行）
//! - spt.parquet                  標準貫入試験（1試験1行）
//! - water_levels.parquet         孔内水位（1測定1行）
//! - survey.parquet               調査情報（1ボーリング1行。build.sql で boreholes に結合する）
//! - colors.parquet               色調の区間
//! - descriptions.parquet         観察記事の区間
//! - density_consistency.parquet  相対密度・相対稠度の区間
//! - samples.parquet              試料採取
//!
//! XML は boring-parser（crates.io）の版ごとの構造体で読む（bed.rs）。
//! 技術者の氏名・資格の登録番号・電話番号は、個人の情報なので取り出さない。

mod bed;
mod labels;
mod tables;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use boring_parser::transform::JgdTransformer;
use clap::Parser;
use encoding_rs::SHIFT_JIS;
use rayon::prelude::*;

use tables::Tables;

#[derive(Parser)]
#[command(name = "borehole-db-maker")]
#[command(about = "Convert BED XML borehole data to Parquet tables")]
struct Cli {
    /// 入力ディレクトリ（BED XMLファイルを含む）。複数指定可
    #[arg(short, long, required = true, action = clap::ArgAction::Append)]
    input: Vec<String>,

    /// 出力ディレクトリ（9つの .parquet を書き出す）
    #[arg(short, long, default_value = ".")]
    output_dir: String,

    /// TKY2JGD.par を含むディレクトリ（地震補正の PatchJGD は使わない）
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/params"))]
    params_dir: String,

    /// 詳細出力
    #[arg(short, long)]
    verbose: bool,
}

/// TKY2JGD.par のパス（main で1回だけ設定する）
static TKY2JGD: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    /// スレッドごとの座標変換器（TKY2JGD.par の読み込みに時間がかかるので、スレッドごとに1回だけ作る）
    static TRANSFORMER: RefCell<Option<JgdTransformer>> = const { RefCell::new(None) };
}

/// 旧日本測地系 → JGD2000 の変換（TKY2JGD）だけを持つ変換器を作る。PatchJGD は読み込まない
fn new_transformer() -> Result<JgdTransformer, String> {
    let path = TKY2JGD.get().expect("TKY2JGD のパスが未設定");
    JgdTransformer::new_tky_only(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn with_transformer<R>(f: impl FnOnce(&JgdTransformer) -> R) -> Result<R, String> {
    TRANSFORMER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(new_transformer()?);
        }
        Ok(f(slot.as_ref().expect("初期化済み")))
    })
}

/// XML ファイルを Shift_JIS として読み、DOCTYPE 宣言の行を外す（quick-xml は DTD を扱えない）。
/// 行をつなぎ直すので、改行は LF にそろう
fn load_file(path: &str) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("IO error: {e}"))?;
    let (content, _, had_errors) = SHIFT_JIS.decode(&bytes);
    if had_errors {
        return Err("Encoding error: failed to decode as Shift-JIS".to_string());
    }
    Ok(content
        .lines()
        .filter(|line| !line.trim_start().starts_with("<!DOCTYPE"))
        .collect::<Vec<_>>()
        .join("\n"))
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

    // TKY2JGD.par の妥当性を事前検証（par_iter 内で初回エラーを出すより早期に失敗させる）
    TKY2JGD
        .set(Path::new(&cli.params_dir).join("TKY2JGD.par"))
        .ok();
    new_transformer()?;

    let start = Instant::now();
    let results: Vec<_> = xml_files
        .par_iter()
        .map(|path| -> Result<Tables, String> {
            let id = Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            load_file(path)
                .and_then(|xml| with_transformer(|tf| bed::parse(&xml, &id, tf))?)
                .map_err(|e| format!("{path}: {e}"))
        })
        .collect();

    let mut tables = Tables::default();
    let mut errors = 0usize;
    for result in results {
        match result {
            Ok(t) => tables.append(t),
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
    tables::write_tables(&tables, out)?;
    let no_ground_level = tables
        .boreholes
        .iter()
        .filter(|b| b.ground_level.is_none())
        .count();
    println!(
        "ボーリング {} 本（うち孔口標高なし {} 本。エラー {} 件）: 地層 {} 行, N値 {} 行, 水位 {} 行, 色調 {} 行, 観察記事 {} 行, 相対密度稠度 {} 行, 試料採取 {} 行を {} に出力 ({:.1}秒)",
        tables.boreholes.len(),
        no_ground_level,
        errors,
        tables.layers.len(),
        tables.spt.len(),
        tables.water_levels.len(),
        tables.colors.len(),
        tables.descriptions.len(),
        tables.density_consistency.len(),
        tables.samples.len(),
        out.display(),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nonexistent_directory_returns_error() {
        assert!(collect_xml_files("/nonexistent/path/that/does/not/exist").is_err());
    }
}
