//! BED XML 1本を boring-parser で読み、9つの表の行に分解する。
//!
//! 版（DTD_version）ごとに boring-parser の構造体が違うので、まず版ごとの関数で必要な要素を
//! 共通の形（`Raw`。XML の文字列のまま）に集め、そこから先の解釈は全版で共通にする。
//!
//! - 1.10            Boring110
//! - 2.00 / 2.01     Boring200（中身は 2.10 の構造体を流用）
//! - 2.10            Boring210
//! - 3.00            Boring300
//! - 4.00            Boring400
//!
//! 座標は旧日本測地系のみ TKY2JGD で JGD2000 に変換し、地震による地殻変動の補正（PatchJGD）はかけない。
//! XML に書かれた座標と測地系コードは source_* 列にそのまま残す。

use boring_parser::boring_structs_110::Boring110;
use boring_parser::boring_structs_200::Boring200;
use boring_parser::boring_structs_210::{
    BasicSurvey210, BoreholeWaterLevel210, Boring210, BoringBasicInfo210, Color210, Core210,
    ObservationalArticle210, OrderInstitution210, RelativeDensityConsistency210,
    SampleCollection210, SoilRockClassification210, StandardPenetrationTest210, SurveyCompany210,
    SurveyPeriod210, SurveyPosition210,
};
use boring_parser::boring_structs_300::Boring300;
use boring_parser::boring_structs_400::Boring400;
use boring_parser::coordinate::{GeoCoordinate, GeoLocation};
use boring_parser::parser::Parse;
use boring_parser::transform::JgdTransformer;

use crate::labels;
use crate::tables::*;

/// 孔口標高を必須にするか。
///
/// 孔口標高が空や「不明」など数として読めないボーリングも、座標が取れれば収録し、
/// ground_level_m を NULL にする。nusamai-geological を使っていたときは孔口標高を必須にしていて、
/// 753本を落としていた。以前の扱いに戻すときは true にする。
const REQUIRE_GROUND_LEVEL: bool = false;

/// N値が読めなかったことを表す値（合計打撃回数が整数でない・書かれていない）
const INVALID_N_VALUE: i32 = -32768;

/// 標準的な貫入量（30cm = 300mm）
const FULL_PENETRATION_MM: f64 = 300.0;

/// XML の DTD_version 属性（"4.00" など）を取り出す
pub fn dtd_version(xml: &str) -> Option<String> {
    let start = xml.find("DTD_version=\"")? + "DTD_version=\"".len();
    let len = xml[start..].find('"')?;
    Some(xml[start..start + len].to_string())
}

/// XML を版に合った構造体で読み、表の行にする。エラーは errors.log に書く文言
pub fn parse(xml: &str, borehole_id: &str, transformer: &JgdTransformer) -> Result<Tables, String> {
    let version = dtd_version(xml);
    let xml_err = |e: Box<dyn std::error::Error>| format!("XML parse error: {e}");
    let to_tables = |raw: Raw| raw.into_tables(borehole_id, version.clone(), transformer);
    match version.as_deref() {
        Some("4.00") => to_tables(raw_400(&Boring400::parse_from_str(xml).map_err(xml_err)?)),
        Some("3.00") => to_tables(raw_300(&Boring300::parse_from_str(xml).map_err(xml_err)?)),
        Some("2.10") => to_tables(raw_210(&Boring210::parse_from_str(xml).map_err(xml_err)?)),
        Some("2.00" | "2.01") => {
            to_tables(raw_200(&Boring200::parse_from_str(xml).map_err(xml_err)?))
        }
        Some("1.10") => to_tables(raw_110(&Boring110::parse_from_str(xml).map_err(xml_err)?)),
        Some(v) => Err(format!("Unsupported BED version: {v}")),
        None => Err("DTD_version がない".to_string()),
    }
}

// ============================================================================
// 版ごとの構造体から、表に必要な要素を集める
// ============================================================================

/// 表に必要な要素（XML の文字列のまま）
struct Raw<'a> {
    geo: GeoLocation,
    borehole_name: Option<&'a str>,
    survey_name: Option<&'a str>,
    project_name: Option<&'a str>,
    organization: Option<&'a str>,
    ground_level: Option<&'a str>,
    total_depth: Option<&'a str>,
    angle: Option<&'a str>,
    azimuth: Option<&'a str>,
    survey_company: Option<&'a str>,
    survey_purpose: Option<&'a str>,
    survey_target: Option<&'a str>,
    survey_address: Option<&'a str>,
    survey_start: Option<String>,
    survey_end: Option<String>,
    layers: Vec<RawLayer<'a>>,
    spt: Vec<RawSpt<'a>>,
    /// 貫入量の単位が mm か（Ver 4.00 で cm から mm に変わった）
    penetration_is_mm: bool,
    water_levels: Vec<RawWaterLevel<'a>>,
    colors: Vec<RawColor<'a>>,
    descriptions: Vec<RawDescription<'a>>,
    density_consistency: Vec<RawDensityConsistency<'a>>,
    samples: Vec<RawSample<'a>>,
}

struct RawLayer<'a> {
    depth: Option<&'a str>,
    name: Option<&'a str>,
    symbol: Option<&'a str>,
    soil_code: Option<&'a str>,
    soil_code_legacy: Option<&'a str>,
}

struct RawSpt<'a> {
    depth: Option<&'a str>,
    total_hit_count: Option<&'a str>,
    total_penetration: Option<&'a str>,
}

struct RawWaterLevel<'a> {
    level: Option<&'a str>,
    measurement_date: Option<&'a str>,
    drilling_status_code: Option<&'a str>,
    drilling_status: Option<&'a str>,
    remarks: Option<&'a str>,
}

struct RawColor<'a> {
    depth: Option<&'a str>,
    name: Option<&'a str>,
}

struct RawDescription<'a> {
    top: Option<&'a str>,
    bottom: Option<&'a str>,
    text: Option<&'a str>,
}

struct RawDensityConsistency<'a> {
    depth: Option<&'a str>,
    density_code: Option<&'a str>,
    density_state: Option<&'a str>,
    consistency_code: Option<&'a str>,
    consistency_state: Option<&'a str>,
}

struct RawSample<'a> {
    top: Option<&'a str>,
    bottom: Option<&'a str>,
    sample_no: Option<&'a str>,
    method_code: Option<&'a str>,
    method_text: Option<&'a str>,
    tests: &'a [String],
}

fn s(v: &Option<String>) -> Option<&str> {
    v.as_deref()
}

/// 9桁の岩石・土コード。最初に出てくる空でない「岩石」をそのまま使う（妥当性の確認や推定はしない）
fn first_rock_code<'a>(rocks: impl Iterator<Item = &'a Option<String>>) -> Option<&'a str> {
    rocks
        .filter_map(|r| r.as_deref())
        .find(|r| !r.trim().is_empty())
}

/// 2.00 / 2.01 / 2.10 / 3.00 / 4.00 で共通の要素（いずれも 2.10 の構造体を流用している）
fn raw_cores_210<'a>(
    colors: &'a [Color210],
    descriptions: &'a [ObservationalArticle210],
    density_consistency: &'a [RelativeDensityConsistency210],
    samples: &'a [SampleCollection210],
) -> (
    Vec<RawColor<'a>>,
    Vec<RawDescription<'a>>,
    Vec<RawDensityConsistency<'a>>,
    Vec<RawSample<'a>>,
) {
    (
        // 2.10 以降の色調名は「色調_色調名」。2.10 のファイルの一部は 1.10 と同じ「色調_状態」に書いているが、
        // boring-parser の構造体にその要素がないため読めない（README の「既知の問題」を参照）
        colors
            .iter()
            .map(|c| RawColor {
                depth: s(&c.depth),
                name: s(&c.color_name),
            })
            .collect(),
        descriptions
            .iter()
            .map(|d| RawDescription {
                top: s(&d.start_depth),
                bottom: s(&d.end_depth),
                text: s(&d.observation),
            })
            .collect(),
        density_consistency
            .iter()
            .map(|d| RawDensityConsistency {
                depth: s(&d.depth),
                density_code: s(&d.relative_density_code),
                density_state: s(&d.relative_density_state),
                consistency_code: s(&d.relative_consistency_code),
                consistency_state: s(&d.relative_consistency_state),
            })
            .collect(),
        samples
            .iter()
            .map(|m| RawSample {
                top: s(&m.start_depth),
                bottom: s(&m.end_depth),
                sample_no: s(&m.sample_number),
                method_code: s(&m.collection_method_code),
                method_text: s(&m.collection_method),
                tests: &m.test_names,
            })
            .collect(),
    )
}

fn raw_spt_210(tests: &[StandardPenetrationTest210]) -> Vec<RawSpt<'_>> {
    tests
        .iter()
        .map(|t| RawSpt {
            depth: s(&t.start_depth),
            total_hit_count: s(&t.total_hit_count),
            total_penetration: s(&t.total_penetration),
        })
        .collect()
}

fn raw_water_levels_210(levels: &[BoreholeWaterLevel210]) -> Vec<RawWaterLevel<'_>> {
    levels
        .iter()
        .map(|w| RawWaterLevel {
            level: s(&w.water_level),
            measurement_date: s(&w.measurement_date),
            drilling_status_code: s(&w.drilling_status_code),
            drilling_status: s(&w.drilling_status),
            remarks: s(&w.water_level_type_remarks),
        })
        .collect()
}

/// 2.00 / 2.01 / 2.10 の地層（土質岩種区分）。記号は土質岩種記号1、旧コードは5桁の分類コード1
fn raw_layers_2xx(classifications: &[SoilRockClassification210]) -> Vec<RawLayer<'_>> {
    classifications
        .iter()
        .map(|c| RawLayer {
            depth: s(&c.depth),
            name: s(&c.classification1),
            symbol: s(&c.code1),
            soil_code: None,
            soil_code_legacy: s(&c.classification_code1),
        })
        .collect()
}

/// 2.00 / 2.01 / 2.10 / 3.00 / 4.00 で共通の標題情報
#[allow(clippy::too_many_arguments)]
fn raw_title_210<'a>(
    geo: GeoLocation,
    basic_name: &'a Option<String>,
    survey_name: &'a Option<String>,
    project_name: &'a Option<String>,
    purpose: &'a Option<String>,
    target: &'a Option<String>,
    order: &'a OrderInstitution210,
    position: &'a SurveyPosition210,
    period: &'a SurveyPeriod210,
    company_name: &'a Option<String>,
    ground_level: &'a Option<String>,
    total_depth: &'a Option<String>,
    angle: &'a Option<String>,
    azimuth: &'a Option<String>,
) -> Raw<'a> {
    Raw {
        geo,
        borehole_name: s(basic_name),
        survey_name: s(survey_name),
        project_name: s(project_name),
        organization: s(&order.name),
        ground_level: s(ground_level),
        total_depth: s(total_depth),
        angle: s(angle),
        azimuth: s(azimuth),
        survey_company: s(company_name),
        survey_purpose: s(purpose),
        survey_target: s(target),
        survey_address: s(&position.address),
        survey_start: labels::text(s(&period.start_date)),
        survey_end: labels::text(s(&period.end_date)),
        layers: Vec::new(),
        spt: Vec::new(),
        penetration_is_mm: false,
        water_levels: Vec::new(),
        colors: Vec::new(),
        descriptions: Vec::new(),
        density_consistency: Vec::new(),
        samples: Vec::new(),
    }
}

fn raw_title_2xx<'a>(
    geo: GeoLocation,
    basic: &'a BasicSurvey210,
    order: &'a OrderInstitution210,
    position: &'a SurveyPosition210,
    period: &'a SurveyPeriod210,
    company: &'a SurveyCompany210,
    info: &'a BoringBasicInfo210,
) -> Raw<'a> {
    raw_title_210(
        geo,
        &basic.boring_name,
        &basic.survey_name,
        &basic.project_name,
        &basic.survey_purpose,
        &basic.survey_target,
        order,
        position,
        period,
        &company.name,
        &info.surface_elevation,
        &info.total_drilling_length,
        &info.angle,
        &info.azimuth,
    )
}

fn raw_core_2xx<'a>(mut raw: Raw<'a>, core: &'a Core210) -> Raw<'a> {
    raw.layers = raw_layers_2xx(&core.soil_rock_classifications);
    raw.spt = raw_spt_210(&core.standard_penetration_tests);
    raw.water_levels = raw_water_levels_210(&core.borehole_water_levels);
    (
        raw.colors,
        raw.descriptions,
        raw.density_consistency,
        raw.samples,
    ) = raw_cores_210(
        &core.colors,
        &core.observational_articles,
        &core.relative_density_consistency,
        &core.sample_collections,
    );
    raw
}

fn raw_400(b: &Boring400) -> Raw<'_> {
    let t = &b.title;
    let mut raw = raw_title_210(
        b.geo_location(),
        &t.basic_info.boring_name,
        &t.basic_info.survey_name,
        &t.basic_info.project_name,
        &t.basic_info.survey_purpose,
        &t.basic_info.survey_target,
        &t.order_institution,
        &t.survey_position,
        &t.survey_period,
        &t.survey_company.name,
        &t.boring_basic_info.surface_elevation,
        &t.boring_basic_info.total_drilling_length,
        &t.boring_basic_info.angle,
        &t.boring_basic_info.azimuth,
    );
    let c = &b.core;
    raw.layers = c
        .engineering_geology_classifications
        .iter()
        .map(|l| RawLayer {
            depth: s(&l.depth),
            name: s(&l.name),
            symbol: s(&l.symbol),
            soil_code: first_rock_code(
                l.rock_groups
                    .iter()
                    .flat_map(|g| &g.rock_soil_codes)
                    .map(|r| &r.rock),
            ),
            soil_code_legacy: None,
        })
        .collect();
    raw.spt = c
        .standard_penetration_tests
        .iter()
        .map(|t| RawSpt {
            depth: s(&t.start_depth),
            total_hit_count: s(&t.total_hit_count),
            total_penetration: s(&t.total_penetration),
        })
        .collect();
    raw.penetration_is_mm = true;
    raw.water_levels = c
        .borehole_water_levels
        .iter()
        .map(|w| RawWaterLevel {
            level: s(&w.water_level),
            measurement_date: s(&w.measurement_date),
            drilling_status_code: s(&w.drilling_status_code),
            drilling_status: s(&w.drilling_status),
            remarks: s(&w.water_level_type_remarks),
        })
        .collect();
    (
        raw.colors,
        raw.descriptions,
        raw.density_consistency,
        raw.samples,
    ) = raw_cores_210(
        &c.colors,
        &c.observational_articles,
        &c.relative_density_consistency,
        &c.sample_collections,
    );
    raw
}

fn raw_300(b: &Boring300) -> Raw<'_> {
    let t = &b.title;
    let mut raw = raw_title_210(
        b.geo_location(),
        &t.basic_info.boring_name,
        &t.basic_info.survey_name,
        &t.basic_info.project_name,
        &t.basic_info.survey_purpose,
        &t.basic_info.survey_target,
        &t.order_institution,
        &t.survey_position,
        &t.survey_period,
        &t.survey_company.name,
        &t.boring_basic_info.surface_elevation,
        &t.boring_basic_info.total_drilling_length,
        &t.boring_basic_info.angle,
        &t.boring_basic_info.azimuth,
    );
    let c = &b.core;
    raw.layers = c
        .rock_soil_classifications
        .iter()
        .map(|l| RawLayer {
            depth: s(&l.depth),
            name: s(&l.rock_soil_name),
            symbol: s(&l.rock_soil_symbol),
            soil_code: first_rock_code(
                l.rock_groups
                    .iter()
                    .flat_map(|g| &g.rock_soil_codes)
                    .map(|r| &r.rock),
            ),
            soil_code_legacy: None,
        })
        .collect();
    raw.spt = raw_spt_210(&c.standard_penetration_tests);
    raw.water_levels = raw_water_levels_210(&c.borehole_water_levels);
    (
        raw.colors,
        raw.descriptions,
        raw.density_consistency,
        raw.samples,
    ) = raw_cores_210(
        &c.colors,
        &c.observational_articles,
        &c.relative_density_consistency,
        &c.sample_collections,
    );
    raw
}

fn raw_210(b: &Boring210) -> Raw<'_> {
    let t = &b.title;
    let raw = raw_title_2xx(
        b.geo_location(),
        &t.basic_info,
        &t.order_institution,
        &t.survey_position,
        &t.survey_period,
        &t.survey_company,
        &t.boring_basic_info,
    );
    raw_core_2xx(raw, &b.core)
}

fn raw_200(b: &Boring200) -> Raw<'_> {
    let t = &b.title;
    let mut raw = raw_title_2xx(
        b.geo_location(),
        &t.basic_info,
        &t.order_institution,
        &t.survey_position,
        &t.survey_period,
        &t.survey_company,
        &t.boring_basic_info,
    );
    // Core200 は Core210 と別の型だが、使う要素はすべて 2.10 の構造体
    let c = &b.core;
    raw.layers = raw_layers_2xx(&c.soil_rock_classifications);
    raw.spt = raw_spt_210(&c.standard_penetration_tests);
    raw.water_levels = raw_water_levels_210(&c.borehole_water_levels);
    (
        raw.colors,
        raw.descriptions,
        raw.density_consistency,
        raw.samples,
    ) = raw_cores_210(
        &c.colors,
        &c.observational_articles,
        &c.relative_density_consistency,
        &c.sample_collections,
    );
    raw
}

fn raw_110(b: &Boring110) -> Raw<'_> {
    let t = &b.title;
    let p = &t.survey_period;
    let c = &b.core;
    Raw {
        geo: b.geo_location(),
        borehole_name: s(&t.basic_info.boring_name),
        survey_name: s(&t.basic_info.survey_name),
        project_name: s(&t.basic_info.project_name),
        organization: s(&t.order_institution.name),
        ground_level: s(&t.boring_basic_info.surface_elevation),
        total_depth: s(&t.boring_basic_info.total_drilling_length),
        angle: s(&t.boring_basic_info.angle),
        azimuth: s(&t.boring_basic_info.azimuth),
        survey_company: s(&t.survey_company.name),
        survey_purpose: s(&t.basic_info.survey_purpose),
        survey_target: s(&t.basic_info.survey_target),
        survey_address: s(&t.survey_position.address),
        // 1.10 の調査期間は年・月・日が別の要素
        survey_start: labels::date_from_parts(s(&p.start_year), s(&p.start_month), s(&p.start_day)),
        survey_end: labels::date_from_parts(s(&p.end_year), s(&p.end_month), s(&p.end_day)),
        // 1.10 には記号の要素がない。symbol には5桁の地質コード1を入れている（2.xx の分類コードとは別の体系で、
        // 公式の対応表もないため soil_code_legacy には入れない）
        layers: c
            .geological_classifications
            .iter()
            .map(|l| RawLayer {
                depth: s(&l.depth),
                name: s(&l.classification1),
                symbol: s(&l.code1),
                soil_code: None,
                soil_code_legacy: None,
            })
            .collect(),
        spt: c
            .standard_penetration_tests
            .iter()
            .map(|t| RawSpt {
                depth: s(&t.start_depth),
                total_hit_count: s(&t.total_hit_count),
                total_penetration: s(&t.total_penetration),
            })
            .collect(),
        penetration_is_mm: false,
        // 1.10 の孔内水位には測定日（年・月・日が別）と掘削状況コードがない形で扱い、水位種別を備考に入れる
        water_levels: c
            .borehole_water_levels
            .iter()
            .map(|w| RawWaterLevel {
                level: s(&w.water_level),
                measurement_date: None,
                drilling_status_code: None,
                drilling_status: None,
                remarks: s(&w.water_level_type),
            })
            .collect(),
        // 1.10 の色調名は「色調_状態」
        colors: c
            .colors
            .iter()
            .map(|x| RawColor {
                depth: s(&x.depth),
                name: s(&x.state),
            })
            .collect(),
        descriptions: c
            .observational_articles
            .iter()
            .map(|d| RawDescription {
                top: s(&d.start_depth),
                bottom: s(&d.end_depth),
                text: s(&d.observation),
            })
            .collect(),
        density_consistency: c
            .relative_density
            .iter()
            .map(|d| RawDensityConsistency {
                depth: s(&d.depth),
                density_code: s(&d.code),
                density_state: s(&d.state),
                consistency_code: s(&d.relative_compaction_code),
                consistency_state: s(&d.relative_compaction_state),
            })
            .collect(),
        // 1.10 の試料採取は「採取試料_*」という名前で、試験名の要素はない
        samples: c
            .core_samples
            .iter()
            .map(|m| RawSample {
                top: s(&m.start_depth),
                bottom: s(&m.end_depth),
                sample_no: s(&m.sample_number),
                method_code: s(&m.collection_method_code),
                method_text: s(&m.method),
                tests: &[],
            })
            .collect(),
    }
}

// ============================================================================
// 全版で共通の解釈
// ============================================================================

/// 有限の数として読む（NaN・無限大は値なし）
fn finite_f64(v: Option<&str>) -> Option<f64> {
    v.and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

/// 下端深度だけが書かれた区間に、1つ前の下端を上端として付ける（XML に書かれた順。最初は 0）。
/// 行にしない区間（色調名がないなど）の下端も、次の区間の上端に使う
fn from_bottoms<'r, T>(
    items: &'r [T],
    bottom: impl Fn(&T) -> Option<&str> + 'r,
) -> impl Iterator<Item = (&'r T, f64, Option<f64>)> + 'r {
    let mut top = 0.0;
    items.iter().map(move |item| {
        let b = labels::depth(bottom(item));
        let row = (item, top, b);
        if let Some(b) = b {
            top = b;
        }
        row
    })
}

impl Raw<'_> {
    fn into_tables(
        self,
        borehole_id: &str,
        bed_version: Option<String>,
        transformer: &JgdTransformer,
    ) -> Result<Tables, String> {
        let v400 = bed_version.as_deref() == Some("4.00");

        let total_depth = self
            .total_depth
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or("Missing required element: 総削孔長")?;
        let ground_level = self.ground_level.and_then(|s| s.parse::<f64>().ok());
        if REQUIRE_GROUND_LEVEL && ground_level.is_none() {
            return Err("Missing required element: 孔口標高".to_string());
        }

        // 座標。経度緯度が読めない・変換できないものは収録しない
        let source = self.geo.to_decimal();
        let (wgs_lon, wgs_lat) = self
            .geo
            .to_wgs84(transformer)
            .ok_or("Missing required element: 緯度経度")?;
        let source_datum_code = source.and(
            self.geo
                .geodetic_system
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        );
        let source_datum = Datum::from_code(source_datum_code.as_deref());
        // 測地系が不明なものは変換の根拠がないので、XML の値をそのまま使う
        let (lon, lat) = match (source_datum, source) {
            (Datum::Unknown, Some(s)) => s,
            _ => (wgs_lon, wgs_lat),
        };

        let id = borehole_id.to_string();
        let mut t = Tables::default();

        // 地層。下端深度が読めない層は1つ前の下端と同じとみなし、厚さが 0 以下になる層は捨てる
        let mut prev = 0.0;
        for l in &self.layers {
            let bottom = l.depth.and_then(|s| s.parse::<f64>().ok()).unwrap_or(prev);
            if prev >= bottom {
                continue;
            }
            let nonblank = |v: Option<&str>| v.filter(|v| !v.trim().is_empty()).map(str::to_string);
            t.layers.push(LayerRow {
                borehole_id: id.clone(),
                layer_no: 0,
                depth_top: prev,
                depth_bottom: bottom,
                soil_name: l.name.unwrap_or_default().to_string(),
                symbol: l.symbol.unwrap_or_default().to_string(),
                soil_code: nonblank(l.soil_code),
                soil_code_legacy: nonblank(l.soil_code_legacy),
            });
            prev = bottom;
        }
        t.layers.sort_by(|a, b| a.depth_top.total_cmp(&b.depth_top));
        for (i, l) in t.layers.iter_mut().enumerate() {
            l.layer_no = i as i32 + 1;
        }

        // 標準貫入試験。開始深度が読めないものは捨てる。貫入量は mm にそろえる（Ver 4.00 は mm、それ以前は cm）
        for x in &self.spt {
            let Some(depth) = finite_f64(x.depth) else {
                continue;
            };
            let n = x
                .total_hit_count
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(INVALID_N_VALUE);
            let valid = n != INVALID_N_VALUE;
            let penetration_mm = finite_f64(x.total_penetration)
                .map(|v| if self.penetration_is_mm { v } else { v * 10.0 })
                .filter(|v| *v >= 0.0);
            // 換算N値 = 打撃回数 × 300mm / 実際の貫入量（30cm に満たずに打ち切った記録を 30cm 相当に引き伸ばす）
            let converted = valid.then(|| match penetration_mm {
                Some(p) if p > 0.0 && p < FULL_PENETRATION_MM => n as f64 * FULL_PENETRATION_MM / p,
                _ => n as f64,
            });
            t.spt.push(SptRow {
                borehole_id: id.clone(),
                depth,
                blow_count: valid.then_some(n),
                penetration_mm,
                n_value_converted: converted,
            });
        }
        t.spt.sort_by(|a, b| a.depth.total_cmp(&b.depth));

        // 孔内水位。水位が読めないものは捨てる
        for w in &self.water_levels {
            let Some(depth) = finite_f64(w.level) else {
                continue;
            };
            t.water_levels.push(WaterLevelRow {
                borehole_id: id.clone(),
                depth,
                measurement_date: w.measurement_date.map(str::to_string),
                drilling_status_code: w.drilling_status_code.map(str::to_string),
                drilling_status: w.drilling_status.map(str::to_string),
                remarks: w.remarks.map(str::to_string),
            });
        }
        t.water_levels.sort_by(|a, b| a.depth.total_cmp(&b.depth));

        // 調査情報。日付の解釈は build.sql で行う
        let purpose_code = labels::text(self.survey_purpose).map(labels::code2);
        let target_code = labels::text(self.survey_target).map(labels::code2);
        t.survey.push(SurveyRow {
            borehole_id: id.clone(),
            survey_company: labels::text(self.survey_company),
            survey_purpose: purpose_code
                .as_deref()
                .and_then(|c| labels::survey_purpose(c, v400)),
            survey_purpose_code: purpose_code,
            survey_target: target_code
                .as_deref()
                .and_then(|c| labels::survey_target(c, v400)),
            survey_target_code: target_code,
            survey_address: labels::text(self.survey_address),
            survey_start_date_raw: self.survey_start,
            survey_end_date_raw: self.survey_end,
        });

        for (c, top, bottom) in from_bottoms(&self.colors, |c| c.depth) {
            if let Some(color) = labels::text(c.name) {
                t.colors.push(ColorRow {
                    borehole_id: id.clone(),
                    depth_top: top,
                    depth_bottom: bottom,
                    color,
                });
            }
        }

        for d in &self.descriptions {
            if let Some(description) = labels::text(d.text) {
                t.descriptions.push(DescriptionRow {
                    borehole_id: id.clone(),
                    depth_top: labels::depth(d.top),
                    depth_bottom: labels::depth(d.bottom),
                    description,
                });
            }
        }

        for (d, top, bottom) in from_bottoms(&self.density_consistency, |d| d.depth) {
            let density_raw = labels::text(d.density_code);
            let consistency_raw = labels::text(d.consistency_code);
            let density_state = labels::text(d.density_state);
            let consistency_state = labels::text(d.consistency_state);
            let dc = labels::scale_code(density_raw.as_deref().unwrap_or_default());
            let cc = labels::scale_code(consistency_raw.as_deref().unwrap_or_default());
            if labels::is_blank_code(&dc)
                && labels::is_blank_code(&cc)
                && density_state.is_none()
                && consistency_state.is_none()
            {
                continue; // 区切りのためだけの空の区間
            }
            t.density_consistency.push(DensityConsistencyRow {
                borehole_id: id.clone(),
                depth_top: top,
                depth_bottom: bottom,
                relative_density: (!labels::is_blank_code(&dc))
                    .then(|| labels::label(labels::relative_density, &dc, density_state.as_deref()))
                    .flatten(),
                relative_density_code: density_raw,
                relative_consistency: (!labels::is_blank_code(&cc))
                    .then(|| {
                        labels::label(
                            labels::relative_consistency,
                            &cc,
                            consistency_state.as_deref(),
                        )
                    })
                    .flatten(),
                relative_consistency_code: consistency_raw,
            });
        }

        for m in &self.samples {
            let method_code = labels::text(m.method_code);
            let row = SampleRow {
                borehole_id: id.clone(),
                sample_no: labels::text(m.sample_no),
                depth_top: labels::depth(m.top),
                depth_bottom: labels::depth(m.bottom),
                method: method_code.as_deref().and_then(labels::sampling_method),
                method_code,
                method_text: labels::text(m.method_text),
                tests: m
                    .tests
                    .iter()
                    .filter_map(|x| labels::text(Some(x)))
                    .collect(),
            };
            // 何も書かれていない行は捨てる（深度 0 は書かれていないのと同じ扱い）
            let present = |v: Option<f64>| v.is_some_and(|v| v != 0.0);
            if row.sample_no.is_some()
                || present(row.depth_top)
                || present(row.depth_bottom)
                || row.method_code.is_some()
                || row.method_text.is_some()
                || !row.tests.is_empty()
            {
                t.samples.push(row);
            }
        }

        t.boreholes.push(BoreholeRow {
            borehole_id: id,
            bed_version,
            borehole_name: self.borehole_name.unwrap_or_default().to_string(),
            survey_name: self.survey_name.unwrap_or_default().to_string(),
            project_name: self.project_name.unwrap_or_default().to_string(),
            organization: self.organization.unwrap_or_default().to_string(),
            lon,
            lat,
            source_lon: source.map(|s| s.0),
            source_lat: source.map(|s| s.1),
            source_datum_code,
            source_datum,
            ground_level,
            total_depth,
            boring_angle: self.angle.and_then(|s| s.parse::<f64>().ok()),
            boring_azimuth: self.azimuth.and_then(|s| s.parse::<f64>().ok()),
        });
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dtd_version() {
        let xml =
            r#"<?xml version="1.0"?><ボーリング情報 DTD_version="4.00"><a/></ボーリング情報>"#;
        assert_eq!(dtd_version(xml).as_deref(), Some("4.00"));
        assert_eq!(dtd_version("<x/>"), None);
    }

    #[test]
    fn test_from_bottoms_uses_skipped_bottoms() {
        let items = [Some("1.0"), None, Some("x"), Some("3.5"), Some("4")];
        let rows: Vec<_> = from_bottoms(&items, |v| *v)
            .map(|(_, top, bottom)| (top, bottom))
            .collect();
        assert_eq!(
            rows,
            vec![
                (0.0, Some(1.0)),
                (1.0, None),
                (1.0, None),
                (1.0, Some(3.5)),
                (3.5, Some(4.0))
            ]
        );
    }

    #[test]
    fn test_first_rock_code() {
        let codes = [
            None,
            Some(String::new()),
            Some("531211000".to_string()),
            Some("100000000".to_string()),
        ];
        assert_eq!(first_rock_code(codes.iter()), Some("531211000"));
        assert_eq!(first_rock_code([None].iter()), None);
    }

    /// TKY2JGD.par（リポジトリには入れていない）があるときだけ、XML から表までを通して確かめる
    fn parse_with_params(xml: &str) -> Option<Tables> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("params/TKY2JGD.par");
        if !path.exists() {
            eprintln!("TKY2JGD.par がないので省略");
            return None;
        }
        let transformer = JgdTransformer::new_tky_only(&path).unwrap();
        Some(parse(xml, "123456789", &transformer).unwrap())
    }

    const LNGLAT: &str = "<経度緯度情報><経度_度>139</経度_度><経度_分>45</経度_分><経度_秒>20.3</経度_秒>\
        <緯度_度>35</緯度_度><緯度_分>40</緯度_分><緯度_秒>30.5</緯度_秒><取得方法コード>1</取得方法コード>\
        <読取精度コード>1</読取精度コード><測地系>00</測地系></経度緯度情報>";

    #[test]
    fn test_parse_110() {
        let xml = format!(
            r#"<ボーリング情報 DTD_version="1.10"><標題情報>
<調査基本情報><事業工事名>工事</事業工事名><調査名>調査</調査名><調査目的>1</調査目的><調査対象>16</調査対象>
<ボーリング名>B-1</ボーリング名><ボーリング連番>1</ボーリング連番><ボーリング総数>1</ボーリング総数></調査基本情報>
{LNGLAT}
<調査位置><調査位置住所>東京都</調査位置住所></調査位置><発注機関><発注機関名称>国</発注機関名称></発注機関>
<調査期間><調査期間_開始年>1990</調査期間_開始年><調査期間_開始月>8</調査期間_開始月><調査期間_開始日></調査期間_開始日>
<調査期間_終了年></調査期間_終了年><調査期間_終了月>9</調査期間_終了月><調査期間_終了日>1</調査期間_終了日></調査期間>
<調査会社><調査会社_名称>　会社　</調査会社_名称><調査会社_TEL>000</調査会社_TEL></調査会社>
<ボーリング基本情報><孔口標高>不明</孔口標高><総掘進長>10.0</総掘進長></ボーリング基本情報>
<試錐機/><ハンマ落下用具/><N値記録用具/><エンジン/><ポンプ/></標題情報>
<コア情報>
<地質区分><地質区分_深度>1.5</地質区分_深度><地質区分_地質名称1>砂</地質区分_地質名称1><地質区分_地質コード1>00300</地質区分_地質コード1></地質区分>
<地質区分><地質区分_深度>1.0</地質区分_深度><地質区分_地質名称1>逆転</地質区分_地質名称1></地質区分>
<地質区分><地質区分_深度>4.0</地質区分_深度><地質区分_地質名称1>粘土</地質区分_地質名称1><地質区分_地質コード1>00600</地質区分_地質コード1></地質区分>
<色調><色調_下端深度>2.0</色調_下端深度><色調_状態>暗灰</色調_状態></色調>
<標準貫入試験><標準貫入試験_開始深度>1.0</標準貫入試験_開始深度><標準貫入試験_合計打撃回数>50</標準貫入試験_合計打撃回数><標準貫入試験_合計貫入量>15</標準貫入試験_合計貫入量></標準貫入試験>
<採取試料><採取試料_上端深度>1.0</採取試料_上端深度><採取試料_下端深度>1.45</採取試料_下端深度><採取試料_試料番号>P-1</採取試料_試料番号><採取試料_採取方法コード>100</採取試料_採取方法コード></採取試料>
</コア情報></ボーリング情報>"#
        );
        let Some(t) = parse_with_params(&xml) else {
            return;
        };

        let b = &t.boreholes[0];
        assert_eq!(b.ground_level, None); // 孔口標高が読めなくても収録する
        assert_eq!(b.total_depth, 10.0);
        assert_eq!(b.source_datum, Datum::Tokyo);
        assert!((b.lon - b.source_lon.unwrap()).abs() > 1e-4); // TKY2JGD で動いている

        // 下端が上端以下の層は捨て、層番号は残った層で振り直す
        let layers: Vec<_> = t
            .layers
            .iter()
            .map(|l| (l.layer_no, l.depth_top, l.depth_bottom, l.symbol.as_str()))
            .collect();
        assert_eq!(layers, vec![(1, 0.0, 1.5, "00300"), (2, 1.5, 4.0, "00600")]);
        assert!(
            t.layers
                .iter()
                .all(|l| l.soil_code.is_none() && l.soil_code_legacy.is_none())
        );

        assert_eq!(t.spt[0].penetration_mm, Some(150.0));
        assert_eq!(t.spt[0].n_value_converted, Some(100.0));

        let s = &t.survey[0];
        assert_eq!(s.survey_company.as_deref(), Some("会社"));
        assert_eq!(
            (s.survey_purpose_code.as_deref(), s.survey_purpose),
            (Some("01"), Some("道路"))
        );
        assert_eq!(s.survey_target, Some("地震"));
        assert_eq!(s.survey_start_date_raw.as_deref(), Some("1990-08"));
        assert_eq!(s.survey_end_date_raw, None);

        assert_eq!(t.colors[0].color, "暗灰");
        assert_eq!(t.samples.len(), 1);
        assert_eq!(t.samples[0].method, Some("標準貫入試験"));
        assert!(t.samples[0].tests.is_empty());
    }

    #[test]
    fn test_parse_210_and_400() {
        let title = |basic_info: &str| {
            format!(
                "<標題情報><調査基本情報><調査目的>99</調査目的><調査対象>22</調査対象>{basic_info}</調査基本情報>{LNGLAT}\
                <調査位置/><発注機関/><調査期間><調査期間_開始年月日>2001-04-01</調査期間_開始年月日></調査期間><調査会社/>"
            )
        };
        let xml_210 = format!(
            r#"<ボーリング情報 DTD_version="2.10">{}
<ボーリング基本情報><孔口標高>5.5</孔口標高><総掘進長>10</総掘進長></ボーリング基本情報><試錐機/><エンジン/><ポンプ/></標題情報>
<コア情報>
<土質岩種区分><土質岩種区分_下端深度>2</土質岩種区分_下端深度><土質岩種区分_土質岩種区分1>砂</土質岩種区分_土質岩種区分1>
<土質岩種区分_土質岩種記号1>S</土質岩種区分_土質岩種記号1><土質岩種区分_分類コード1>02100</土質岩種区分_分類コード1></土質岩種区分>
<色調><色調_下端深度>2</色調_下端深度><色調_状態>灰</色調_状態></色調>
<相対密度稠度><相対密度稠度_下端深度>1</相対密度稠度_下端深度><相対密度_コード>0</相対密度_コード><相対稠度_コード>0</相対稠度_コード></相対密度稠度>
<相対密度稠度><相対密度稠度_下端深度>2</相対密度稠度_下端深度><相対密度_コード>01</相対密度_コード><相対稠度_コード>9</相対稠度_コード><相対稠度_状態>やや硬い</相対稠度_状態></相対密度稠度>
</コア情報></ボーリング情報>"#,
            title("")
        );
        let Some(t) = parse_with_params(&xml_210) else {
            return;
        };
        assert_eq!(t.boreholes[0].ground_level, Some(5.5));
        assert_eq!(t.layers[0].soil_code_legacy.as_deref(), Some("02100"));
        assert_eq!(t.layers[0].soil_code, None);
        assert_eq!(t.survey[0].survey_purpose, None); // 99 は 4.00 のコード
        assert_eq!(
            t.survey[0].survey_start_date_raw.as_deref(),
            Some("2001-04-01")
        );
        // 2.10 の構造体は「色調_状態」を読まない
        assert!(t.colors.is_empty());
        // 空の区間は行にしないが、その下端は次の区間の上端になる
        assert_eq!(t.density_consistency.len(), 1);
        let d = &t.density_consistency[0];
        assert_eq!((d.depth_top, d.depth_bottom), (1.0, Some(2.0)));
        assert_eq!(
            (
                d.relative_density_code.as_deref(),
                d.relative_density.as_deref()
            ),
            (Some("01"), Some("非常に緩い"))
        );
        assert_eq!(d.relative_consistency.as_deref(), Some("やや硬い"));

        let xml_400 = format!(
            r#"<ボーリング情報 DTD_version="4.00"><基礎情報><公開フラグ/></基礎情報>{}
<ボーリング基本情報><総削孔長>10</総削孔長></ボーリング基本情報><試錐機/><エンジン/><ポンプ/></標題情報>
<コア情報>
<工学的地質区分名現場土質名><工学的地質区分名現場土質名_下端深度>2</工学的地質区分名現場土質名_下端深度>
<工学的地質区分名現場土質名_工学的地質区分名現場土質名>細砂</工学的地質区分名現場土質名_工学的地質区分名現場土質名>
<工学的地質区分名現場土質名_岩石群><工学的地質区分名現場土質名_岩石群コード>1</工学的地質区分名現場土質名_岩石群コード>
<工学的地質区分名現場土質名_岩石土コード><工学的地質区分名現場土質名_岩石></工学的地質区分名現場土質名_岩石></工学的地質区分名現場土質名_岩石土コード>
<工学的地質区分名現場土質名_岩石土コード><工学的地質区分名現場土質名_岩石>531211300</工学的地質区分名現場土質名_岩石></工学的地質区分名現場土質名_岩石土コード>
</工学的地質区分名現場土質名_岩石群></工学的地質区分名現場土質名>
<標準貫入試験><標準貫入試験_開始深度>1</標準貫入試験_開始深度><標準貫入試験_合計打撃回数>50</標準貫入試験_合計打撃回数><標準貫入試験_合計貫入量>150</標準貫入試験_合計貫入量></標準貫入試験>
<試料採取><試料採取_上端深度>0</試料採取_上端深度><試料採取_下端深度></試料採取_下端深度><試料採取_試料番号></試料採取_試料番号><試料採取_採取方法コード></試料採取_採取方法コード></試料採取>
<試料採取><試料採取_上端深度>1</試料採取_上端深度><試料採取_下端深度>1.3</試料採取_下端深度><試料採取_試料番号>T-1</試料採取_試料番号>
<試料採取_採取方法コード>200</試料採取_採取方法コード><試料採取_試験名>粒度</試料採取_試験名><試料採取_試験名> 含水比 </試料採取_試験名></試料採取>
</コア情報></ボーリング情報>"#,
            title("<ボーリング名>B-2</ボーリング名>")
        );
        let Some(t) = parse_with_params(&xml_400) else {
            return;
        };
        assert_eq!(t.boreholes[0].ground_level, None);
        assert_eq!(t.boreholes[0].borehole_name, "B-2");
        assert_eq!(t.layers[0].soil_code.as_deref(), Some("531211300"));
        assert_eq!(t.survey[0].survey_purpose, Some("その他"));
        assert_eq!(t.survey[0].survey_target, Some("自然斜面"));
        assert_eq!(t.spt[0].penetration_mm, Some(150.0)); // 4.00 は mm のまま
        // 深度 0 しか書かれていない試料は行にしない
        assert_eq!(t.samples.len(), 1);
        assert_eq!(t.samples[0].tests, vec!["粒度", "含水比"]);
    }
}
