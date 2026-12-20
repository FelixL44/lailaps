//! Zero-pixel-decode EXIF header extractor (used in `B2` metadata BM25 and Pass 1 ingestion).
//!
//! Only parses the tiny EXIF APP1/TIFF metadata header (~2–16 KB) via `kamadak-exif` without
//! decoding image pixels, and strictly skips cloud dataless stubs.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use exif::{In, Tag, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FastExifMeta {
    /// Raw EXIF `DateTimeOriginal` normalized to `YYYY-MM-DD` if parseable.
    pub date_iso: Option<String>,
    /// Extracted 4-digit capture year (e.g. `"2019"`).
    pub year: Option<String>,
    /// Extracted `YYYY-MM` (e.g. `"2019-07"`).
    pub year_month: Option<String>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
}

impl FastExifMeta {
    pub fn is_empty(&self) -> bool {
        self.date_iso.is_none()
            && self.camera_make.is_none()
            && self.camera_model.is_none()
            && self.gps_lat.is_none()
    }

    /// Formats raw EXIF basis tokens for `B2` metadata BM25 (0 Byte content / 0 GeoNames lookup).
    pub fn to_b2_metadata_text(&self) -> String {
        let mut parts = Vec::new();
        if let Some(y) = &self.year {
            parts.push(y.clone());
        }
        if let Some(ym) = &self.year_month {
            parts.push(ym.clone());
        }
        if let Some(d) = &self.date_iso {
            parts.push(d.clone());
        }
        if let Some(make) = &self.camera_make {
            parts.push(make.clone());
        }
        if let Some(model) = &self.camera_model {
            parts.push(model.clone());
        }
        parts.join(" ")
    }
}

pub fn is_exif_capable_extension(ext_lower: &str) -> bool {
    matches!(
        ext_lower,
        "jpg" | "jpeg" | "tif" | "tiff" | "heic" | "heif" | "webp" | "png"
    )
}

/// Reads EXIF header tags from `path` without decoding image pixels.
/// Caller must ensure `path` is not a cloud dataless stub before invoking.
pub fn read_fast_exif(path: &Path) -> Option<FastExifMeta> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if !is_exif_capable_extension(&ext) {
        return None;
    }

    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(32 * 1024, file);
    let exif_data = exif::Reader::new().read_from_container(&mut reader).ok()?;

    let mut meta = FastExifMeta::default();

    // DateTimeOriginal (preferred) or DateTimeDigitized / DateTime
    let dt_field = exif_data
        .get_field(Tag::DateTimeOriginal, In::PRIMARY)
        .or_else(|| exif_data.get_field(Tag::DateTimeDigitized, In::PRIMARY))
        .or_else(|| exif_data.get_field(Tag::DateTime, In::PRIMARY));
    if let Some(f) = dt_field {
        let raw = f.display_value().to_string();
        if let Some((y, ym, iso)) = parse_exif_date(&raw) {
            meta.year = Some(y);
            meta.year_month = Some(ym);
            meta.date_iso = Some(iso);
        }
    }

    if let Some(f) = exif_data.get_field(Tag::Make, In::PRIMARY) {
        let s = f.display_value().to_string().trim_matches('"').trim().to_string();
        if !s.is_empty() {
            meta.camera_make = Some(s);
        }
    }
    if let Some(f) = exif_data.get_field(Tag::Model, In::PRIMARY) {
        let s = f.display_value().to_string().trim_matches('"').trim().to_string();
        if !s.is_empty() {
            meta.camera_model = Some(s);
        }
    }

    if let (Some(lat_f), Some(lat_ref), Some(lon_f), Some(lon_ref)) = (
        exif_data.get_field(Tag::GPSLatitude, In::PRIMARY),
        exif_data.get_field(Tag::GPSLatitudeRef, In::PRIMARY),
        exif_data.get_field(Tag::GPSLongitude, In::PRIMARY),
        exif_data.get_field(Tag::GPSLongitudeRef, In::PRIMARY),
    ) {
        if let (Some(mut lat), Some(mut lon)) = (
            dms_value_to_decimal(&lat_f.value),
            dms_value_to_decimal(&lon_f.value),
        ) {
            let lref = lat_ref.display_value().to_string();
            let oref = lon_ref.display_value().to_string();
            if lref.contains('S') || lref.contains('s') {
                lat = -lat.abs();
            }
            if oref.contains('W') || oref.contains('w') {
                lon = -lon.abs();
            }
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                meta.gps_lat = Some(lat);
                meta.gps_lon = Some(lon);
            }
        }
    }

    (!meta.is_empty()).then_some(meta)
}

fn parse_exif_date(raw: &str) -> Option<(String, String, String)> {
    // Handles both "2019-07-18 18:45:12" (kamadak display) and "2019:07:18 18:45:12"
    let cleaned = raw.trim().trim_matches('"');
    let date_part = cleaned.split_whitespace().next()?;
    let parts: Vec<&str> = date_part.split(['-', ':', '/']).collect();
    if parts.len() < 3 {
        return None;
    }
    let (y, m, d) = (parts[0], parts[1], parts[2]);
    if y.len() == 4 && m.len() == 2 && d.len() == 2 && y.chars().all(|c| c.is_ascii_digit()) {
        Some((
            y.to_string(),
            format!("{y}-{m}"),
            format!("{y}-{m}-{d}"),
        ))
    } else {
        None
    }
}

fn dms_value_to_decimal(val: &Value) -> Option<f64> {
    let Value::Rational(rats) = val else {
        return None;
    };
    if rats.len() < 3 {
        return None;
    }
    let to_f64 = |idx: usize| -> Option<f64> {
        let r = rats[idx];
        if r.denom == 0 {
            None
        } else {
            Some(r.num as f64 / r.denom as f64)
        }
    };
    let deg = to_f64(0)?;
    let min = to_f64(1)?;
    let sec = to_f64(2)?;
    Some(deg + min / 60.0 + sec / 3600.0)
}
