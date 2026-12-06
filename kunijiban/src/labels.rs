//! コード表と、文字列・数値の読み方。
//!
//! コードは版ごとのコード表でラベルに直す（地質・土質調査成果電子納品要領の付属資料、Ver 1.10 / 2.10 / 3.00 / 4.00）。
//! 表にないコードはラベルを空にし、コードの原文は必ず残す。
//!
//! 調査情報・色調・観察記事・相対密度稠度・試料採取の値は、以前の extract_bed.py（Python）と同じ読み方をする:
//! 前後の空白（全角空白を含む）を外し、空なら値なしにする。深度は全角数字も数として読む。

/// 前後から外す空白。Python の str.strip() と同じ範囲（Unicode の空白と、制御文字の \x1c〜\x1f）
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// 10進数字（半角・全角）を半角にする
fn decimal(c: char) -> Option<char> {
    match c {
        '0'..='9' => Some(c),
        '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32),
        _ => None,
    }
}

/// 要素の文字列。改行を LF にそろえ、前後の空白を外す。空なら None
pub fn text(v: Option<&str>) -> Option<String> {
    let v = v?.replace("\r\n", "\n");
    let v = v.trim_matches(is_space);
    (!v.is_empty()).then(|| v.to_string())
}

/// 文字列を数として読む（Python の float() と同じく、全角数字と数字の間の「_」も受け付ける）
pub fn float(s: &str) -> Option<f64> {
    let chars: Vec<char> = s.trim_matches(is_space).chars().collect();
    let mut ascii = String::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            let between_digits = i > 0
                && i + 1 < chars.len()
                && decimal(chars[i - 1]).is_some()
                && decimal(chars[i + 1]).is_some();
            if !between_digits {
                return None;
            }
            continue;
        }
        ascii.push(decimal(c).unwrap_or(c));
    }
    ascii.parse::<f64>().ok()
}

/// 深度の要素を数として読む。書かれていない・数でないときは None
pub fn depth(v: Option<&str>) -> Option<f64> {
    text(v).and_then(|s| float(&s))
}

fn all_digits(v: &str) -> bool {
    !v.is_empty() && v.chars().all(|c| decimal(c).is_some())
}

/// 調査目的・対象は「1」のようにゼロ埋めされていないことがあるので、1桁なら 0 を付ける
pub fn code2(v: String) -> String {
    if v.chars().count() == 1 && all_digits(&v) {
        format!("0{v}")
    } else {
        v
    }
}

/// 01〜09 は 3.00 以前の区分のゼロ埋めなので、1〜9 として引く。00 は 0（空白）になる
pub fn scale_code(v: &str) -> String {
    if !all_digits(v) {
        return v.to_string();
    }
    let ascii: String = v.chars().filter_map(decimal).collect();
    let n = ascii.trim_start_matches('0');
    match n.len() {
        0 => "0".to_string(),
        1 => n.to_string(),
        _ => v.to_string(),
    }
}

/// 幅に満たない数字の前を 0 で埋める（先頭の符号の後ろに入れる。Python の str.zfill と同じ）
pub fn zfill(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n >= width {
        return s.to_string();
    }
    let pad = "0".repeat(width - n);
    match s.chars().next() {
        Some(sign @ ('+' | '-')) => format!("{sign}{pad}{}", &s[1..]),
        _ => format!("{pad}{s}"),
    }
}

/// Ver 1.10 の調査期間（年・月・日が別の要素）を「年-月-日」にする。年がなければ None
pub fn date_from_parts(
    year: Option<&str>,
    month: Option<&str>,
    day: Option<&str>,
) -> Option<String> {
    let parts = [text(year), text(month), text(day)];
    parts[0].as_ref()?;
    Some(
        parts
            .iter()
            .flatten()
            .map(|p| zfill(p, 2))
            .collect::<Vec<_>>()
            .join("-"),
    )
}

// 調査目的・調査対象。01〜17 はどの版でも同じ。4.00 で「その他」が 99 に移り、ダム・自然斜面が加わった

pub fn survey_purpose(code: &str, v400: bool) -> Option<&'static str> {
    let label = match code {
        "01" => "道路",
        "02" => "鉄道",
        "03" => "空港",
        "04" => "港湾",
        "05" => "下水道",
        "06" => "上水道",
        "07" => "工業用水",
        "08" => "河川",
        "09" => "砂防",
        "10" => "海岸・海洋",
        "11" => "農業",
        "12" => "発送電",
        "13" => "都市計画",
        "14" => "建築",
        "15" => "土地造成",
        "16" => "資源開発",
        "17" => "資源備蓄・廃棄物貯蔵",
        "18" if !v400 => "その他",
        "19" if v400 => "ダム",
        "99" if v400 => "その他",
        _ => return None,
    };
    Some(label)
}

pub fn survey_target(code: &str, v400: bool) -> Option<&'static str> {
    let label = match code {
        "01" => "構造物基礎",
        "02" => "舗装路盤（道路路盤・空港路盤）",
        "03" => "鉄道路盤",
        "04" => "トンネル・地下空洞",
        "05" => "橋梁・高架",
        "06" => "ダム・溜池",
        "07" => "地上水路",
        "08" => "地下水路",
        "09" => "護岸",
        "10" => "砂防",
        "11" => "掘削・掘削のり面",
        "12" => "盛土・埋立て盛土のり面",
        "13" => "地すべり・斜面崩壊",
        "14" => "環境",
        "15" => "地盤沈下",
        "16" if !v400 => "地震",
        "16" => "地震・耐震",
        "17" => "水資源調査",
        "18" => "地熱温泉調査",
        "19" => "資源調査",
        "20" => "岩石（土）材料調査",
        "21" if !v400 => "その他",
        "22" if v400 => "自然斜面",
        "99" if v400 => "その他",
        _ => return None,
    };
    Some(label)
}

// 相対密度・相対稠度。3.00 までは 0〜9、4.00 は 00・10〜50・99 なので、コードの値で区別できる
// （3.00 以前のものがまれに 01 のようにゼロ埋めされているので、scale_code でゼロを外してから引く）。
// 相対稠度は 4.00 で区分そのものが変わった（旧の「硬い」と新の「硬い」は別の段階）

pub fn relative_density(code: &str) -> Option<&'static str> {
    let label = match code {
        "1" | "10" => "非常に緩い",
        "2" | "20" => "緩い",
        "3" | "30" => "中ぐらい",
        "4" | "40" => "密な",
        "5" | "50" => "非常に密な",
        "9" | "99" => "その他",
        _ => return None,
    };
    Some(label)
}

pub fn relative_consistency(code: &str) -> Option<&'static str> {
    let label = match code {
        "1" => "軟らかい",
        "2" => "中位",
        "3" => "硬い",
        "4" => "非常に硬い",
        "5" => "固結した",
        "9" => "その他",
        "10" => "非常に軟らかい",
        "20" => "軟らかい",
        "30" => "締まった",
        "40" => "硬い",
        "50" => "非常に硬い",
        "99" => "その他",
        _ => return None,
    };
    Some(label)
}

/// 区分が書かれていないことを表すコード（scale_code の後）
pub fn is_blank_code(code: &str) -> bool {
    matches!(code, "" | "0" | "00")
}

/// コードからラベルを引く。「その他」なら記入された状態を、表にないコードなら記入された状態（なければ空）を使う
pub fn label(
    table: fn(&str) -> Option<&'static str>,
    code: &str,
    state: Option<&str>,
) -> Option<String> {
    if matches!(code, "9" | "99")
        && let Some(s) = state
    {
        return Some(s.to_string());
    }
    table(code)
        .map(str::to_string)
        .or_else(|| state.map(str::to_string))
}

/// 試料採取方法。版ごとに足されたり外されたりしたが、同じコードが別の意味になったことはない
pub fn sampling_method(code: &str) -> Option<&'static str> {
    let label = match code {
        "100" => "標準貫入試験",
        "200" => "固定ピストン式シンウォールサンプラー（水圧式）",
        "250" => "固定ピストン式シンウォールサンプラー（エクステンションロッド式）",
        "300" => "ロータリー式二重管サンプラー",
        "350" => "ロータリー式スリーブ内蔵二重管サンプラー",
        "400" => "ロータリー式三重管サンプラー",
        "450" => "ロータリー式チューブサンプリング",
        "500" => "その他", // 1.10 の「その他」。2.x / 3.00 のファイルでも使われている
        "501" => "フリーピストン式シンウォールサンプラー",
        "502" => "オープンドライブサンプラー",
        "503" => "追い切りサンプラー",
        "504" => "水圧式（オスターバーグ型）サンプラー",
        "505" => "コンポジットサンプラー",
        "506" => "リジッドサンプラー",
        "507" => "フォイルサンプラー",
        "508" => "サンドサンプラー",
        "509" => "コアバレルによるサンプリング",
        "510" => "オーガー",
        "999" => "その他",
        _ => return None,
    };
    Some(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text() {
        assert_eq!(text(Some("　砂礫 \n")).as_deref(), Some("砂礫"));
        assert_eq!(text(Some("a\r\nb")).as_deref(), Some("a\nb"));
        assert_eq!(text(Some(" 　")), None);
        assert_eq!(text(None), None);
    }

    #[test]
    fn test_float() {
        assert_eq!(float("1.55"), Some(1.55));
        assert_eq!(float(" １２.５ "), Some(12.5));
        assert_eq!(float("1_000"), Some(1000.0));
        assert_eq!(float("_1"), None);
        assert_eq!(float("1.5m"), None);
        assert_eq!(float(""), None);
        assert_eq!(depth(Some("")), None);
    }

    #[test]
    fn test_codes() {
        assert_eq!(code2("1".into()), "01");
        assert_eq!(code2("12".into()), "12");
        assert_eq!(scale_code("01"), "1");
        assert_eq!(scale_code("00"), "0");
        assert_eq!(scale_code("10"), "10");
        assert_eq!(scale_code("99"), "99");
        assert_eq!(scale_code("x"), "x");
        assert_eq!(scale_code(""), "");
    }

    #[test]
    fn test_zfill_and_dates() {
        assert_eq!(zfill("5", 2), "05");
        assert_eq!(zfill("1990", 2), "1990");
        assert_eq!(zfill("-1", 3), "-01");
        assert_eq!(
            date_from_parts(Some("1990"), Some("8"), None).as_deref(),
            Some("1990-08")
        );
        assert_eq!(date_from_parts(None, Some("8"), Some("1")), None);
    }

    #[test]
    fn test_label() {
        assert_eq!(label(relative_density, "2", None).as_deref(), Some("緩い"));
        assert_eq!(
            label(relative_density, "9", Some("ゆるい")).as_deref(),
            Some("ゆるい")
        );
        assert_eq!(
            label(relative_density, "9", None).as_deref(),
            Some("その他")
        );
        assert_eq!(
            label(relative_density, "7", Some("状態")).as_deref(),
            Some("状態")
        );
        assert_eq!(label(relative_density, "7", None), None);
        assert_eq!(survey_purpose("18", false), Some("その他"));
        assert_eq!(survey_purpose("18", true), None);
        assert_eq!(survey_target("16", true), Some("地震・耐震"));
    }
}
