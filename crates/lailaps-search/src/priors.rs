//! Deterministic (< 1 ms, no LLM) query parsing for the `S4` modality gate and `S5` episodic priors.
//!
//! - Modality: photo cue (`Foto`, `photo`, `imagen` …) vs. document cue (`PDF`, `Scan`, `Rechnung` …).
//! - File type: `Excel`, `Word`, `slides`, `PDF` … (FEL-257).
//! - Time: explicit year (`2019`), season (`Sommer`, `winter`, `verano` …), relative (`letzten Sommer`).
//! - Dates are compared against the *content* date (page-1 / EXIF) or, for the ablation, `mtime`.

use crate::stopwords::ascii_fold_lowercase;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryModality {
    Photo,
    Document,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeHint {
    pub year: Option<i32>,
    pub season: Option<Season>,
}

impl TimeHint {
    pub fn is_empty(&self) -> bool {
        self.year.is_none() && self.season.is_none()
    }
}

const PHOTO_CUES: &[&str] = &[
    "foto", "fotos", "photo", "photos", "bild", "bilder", "picture", "pictures", "pic", "imagen",
    "imagenes", "selfie", "strandfoto", "urlaubsfoto", "screenshot", "screenshots",
];
const DOC_CUES: &[&str] = &[
    "pdf", "scan", "gescannt", "gescannte", "gescannter", "eingescannt", "eingescannter", "dokument",
    "rechnung", "vertrag", "bescheid", "bescheinigung", "beleg", "tabelle", "folie", "praesentation",
    "invoice", "contract", "receipt", "certificate", "document", "spreadsheet", "slides", "factura",
    "contrato", "documento",
];

const DOC_SUFFIXES: &[&str] = &["vertrag", "rechnung", "bescheid", "bescheinigung", "dokument"];

/// A file type the query names. Weak evidence: "Word" and "slides" also occur as plain words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    Spreadsheet,
    TextDocument,
    Slides,
    Pdf,
}

impl FileType {
    pub fn matches(self, filename: &str) -> bool {
        let ext = filename.rsplit_once('.').map(|(_, e)| e.trim().to_ascii_lowercase()).unwrap_or_default();
        let known: &[&str] = match self {
            Self::Spreadsheet => &["xlsx", "xls", "xlsm", "csv", "numbers", "ods"],
            Self::TextDocument => &["docx", "doc", "odt", "pages", "rtf"],
            // Slides are often passed on as a PDF.
            Self::Slides => &["pptx", "ppt", "key", "odp", "pdf"],
            Self::Pdf => &["pdf"],
        };
        known.contains(&ext.as_str())
    }
}

/// The first file type named in the query. A "Screenshot einer Excel-Tabelle" is a picture, not a table.
pub fn parse_file_type(query: &str) -> Option<FileType> {
    let toks = tokens(query);
    if toks.iter().any(|t| is_photo_cue(t)) {
        return None;
    }
    toks.iter().find_map(|t| {
        Some(match t.as_str() {
            "excel" | "xls" | "xlsx" | "csv" | "spreadsheet" | "tabelle" | "exceltabelle" => FileType::Spreadsheet,
            "word" | "doc" | "docx" | "worddokument" => FileType::TextDocument,
            "powerpoint" | "ppt" | "pptx" | "keynote" | "slides" | "folie" | "folien" | "prasentation"
            | "praesentation" | "presentation" | "presentacion" | "diapositivas" => FileType::Slides,
            "pdf" => FileType::Pdf,
            _ => return None,
        })
    })
}

fn tokens(query: &str) -> Vec<String> {
    ascii_fold_lowercase(query)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

/// Compound words like "Strandfoto" / "Bergwanderung Foto" still count as photo cues.
fn is_photo_cue(t: &str) -> bool {
    PHOTO_CUES.contains(&t) || t.ends_with("foto") || t.ends_with("fotos")
}

pub fn parse_modality(query: &str) -> QueryModality {
    let toks = tokens(query);
    let photo = toks.iter().any(|t| is_photo_cue(t));
    // German compounds: "Mietvertrag", "Steuerbescheid", "Studienbescheinigung".
    let doc = toks
        .iter()
        .any(|t| DOC_CUES.contains(&t.as_str()) || DOC_SUFFIXES.iter().any(|s| t.ends_with(s)));
    match (photo, doc) {
        (true, false) => QueryModality::Photo,
        (false, true) => QueryModality::Document,
        _ => QueryModality::Unknown,
    }
}

fn season_of_token(t: &str) -> Option<Season> {
    Some(match t {
        "sommer" | "summer" | "verano" | "verao" | "sommerurlaub" => Season::Summer,
        "winter" | "invierno" | "inverno" | "winterurlaub" => Season::Winter,
        "herbst" | "autumn" | "fall" | "otono" | "outono" => Season::Autumn,
        "fruehling" | "fruhling" | "fruehjahr" | "fruhjahr" | "spring" | "primavera" => Season::Spring,
        _ => return None,
    })
}

fn season_of_month(m: u32) -> Season {
    match m {
        3..=5 => Season::Spring,
        6..=8 => Season::Summer,
        9..=11 => Season::Autumn,
        _ => Season::Winter,
    }
}

/// `today` = (year, month) used only to resolve relative phrases like "letzten Sommer".
pub fn parse_time(query: &str, today: (i32, u32)) -> TimeHint {
    let toks = tokens(query);
    let mut hint = TimeHint::default();
    let mut relative = false;
    for t in &toks {
        if t.len() == 4 {
            if let Ok(y) = t.parse::<i32>() {
                if (1970..=2100).contains(&y) {
                    hint.year = Some(y);
                }
            }
        }
        if let Some(s) = season_of_token(t) {
            hint.season = Some(s);
        }
        if matches!(t.as_str(), "letzten" | "letzter" | "letztes" | "vergangenen" | "last" | "pasado" | "passado") {
            relative = true;
        }
    }
    if relative && hint.year.is_none() {
        if let Some(s) = hint.season {
            // Most recent *completed* occurrence (winter Y = Dec Y .. Feb Y+1).
            hint.year = (today.0 - 2..=today.0).rev().find(|&y| {
                let end = match s {
                    Season::Spring => (y, 5),
                    Season::Summer => (y, 8),
                    Season::Autumn => (y, 11),
                    Season::Winter => (y + 1, 2),
                };
                end < today
            });
        }
    }
    hint
}

/// The query without the year that `hint` stands for: once understood as a time it must not also
/// match as a word ("2024" in a file name) or colour the image search (FEL-257).
pub fn without_year(query: &str, hint: &TimeHint) -> String {
    let Some(year) = hint.year.map(|y| y.to_string()) else { return query.to_string() };
    let rest: String = query
        .split_inclusive(|c: char| !c.is_alphanumeric())
        .filter(|w| w.trim_end_matches(|c: char| !c.is_alphanumeric()) != year)
        .collect();
    if rest.chars().any(char::is_alphanumeric) { rest } else { query.to_string() }
}

/// `+1` full match, `0` unknown/partial, `-1` contradicts. `date` is `YYYY-MM-DD`.
pub fn time_agreement(hint: &TimeHint, date: Option<&str>) -> i8 {
    if hint.is_empty() {
        return 0;
    }
    let Some(d) = date else { return 0 };
    let (Some(y), Some(m)) = (
        d.get(0..4).and_then(|s| s.parse::<i32>().ok()),
        d.get(5..7).and_then(|s| s.parse::<u32>().ok()),
    ) else {
        return 0;
    };
    let year_ok = hint.year.is_none_or(|hy| {
        // Winter spans the year boundary: "Winter 2021" also covers Jan/Feb 2022.
        hy == y || (hint.season == Some(Season::Winter) && m <= 2 && hy + 1 == y)
    });
    let season_ok = hint.season.is_none_or(|s| season_of_month(m) == s);
    match (year_ok, season_ok) {
        (true, true) => 1,
        (false, _) => -1,
        (true, false) => 0,
    }
}

/// Unix seconds → `YYYY-MM-DD` (UTC), Howard Hinnant's civil-from-days.
pub fn unix_secs_to_ymd(secs: i64) -> String {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Query tokens that are long enough to be place names (for overlap with geo place tokens).
pub fn query_place_candidates(query: &str) -> Vec<String> {
    tokens(query).into_iter().filter(|t| t.len() >= 4 && t.parse::<i32>().is_err()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modality_time_and_dates() {
        assert_eq!(parse_modality("Strandfoto aus Cancún Mexiko vom Sommer 2019"), QueryModality::Photo);
        assert_eq!(parse_modality("Gescannte Geburtsurkunde vom Standesamt"), QueryModality::Document);
        assert_eq!(parse_modality("Cargo.toml"), QueryModality::Unknown);
        assert_eq!(parse_modality("Mietvertrag Lissabon"), QueryModality::Document);

        let h = parse_time("Strandfoto aus Cancún vom Sommer 2019", (2026, 12));
        assert_eq!(h, TimeHint { year: Some(2019), season: Some(Season::Summer) });
        assert_eq!(time_agreement(&h, Some("2019-07-14")), 1);
        assert_eq!(time_agreement(&h, Some("2019-12-01")), 0);
        assert_eq!(time_agreement(&h, Some("2026-11-28")), -1);
        assert_eq!(time_agreement(&h, None), 0);

        let w = parse_time("Bergwanderung Innsbruck im Winter 2021", (2026, 12));
        assert_eq!(time_agreement(&w, Some("2022-01-10")), 1);

        // December 2026: "letzten Sommer" = summer 2026, "letzten Winter" = winter 2025/26.
        assert_eq!(parse_time("Fotos vom letzten Sommer", (2026, 12)).year, Some(2026));
        assert_eq!(parse_time("last winter photos", (2026, 12)).year, Some(2025));

        assert_eq!(parse_modality("Screenshot vom Fahrplan"), QueryModality::Photo);
        assert_eq!(parse_modality("pictures of the dog in the snow"), QueryModality::Photo);
        assert_eq!(parse_modality("enrolment certificate from Mexico"), QueryModality::Document);
        assert_eq!(parse_modality("receipt for the bike"), QueryModality::Document);
        assert_eq!(parse_file_type("Excel zur Steuer"), Some(FileType::Spreadsheet));
        assert_eq!(parse_file_type("Präsentation Statistik"), Some(FileType::Slides));
        assert_eq!(parse_file_type("Mietvertrag Lissabon"), None);
        assert_eq!(parse_file_type("Screenshot einer Excel Tabelle"), None);
        assert!(FileType::TextDocument.matches("Lebenslauf .DOCX") && !FileType::TextDocument.matches("Word.pdf"));

        let year = |q: &str| without_year(q, &parse_time(q, (2026, 12)));
        assert_eq!(year("Frau in Rom 2024"), "Frau in Rom ");
        assert_eq!(year("Steuer_2024.pdf"), "Steuer_pdf");
        assert_eq!(year("Rechnung 20245"), "Rechnung 20245");
        assert_eq!(year("Fotos vom letzten Sommer"), "Fotos vom letzten Sommer");
        assert_eq!(year("2024"), "2024");

        assert_eq!(unix_secs_to_ymd(0), "1970-01-01");
        assert_eq!(unix_secs_to_ymd(1_795_824_000), "2026-11-28");
    }
}
