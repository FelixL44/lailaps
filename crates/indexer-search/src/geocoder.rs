//! Offline EXIF Reverse-Geocoder & Zero-LLM Temporal/Provenance Enrichment (FEL-199, PLAN.md §3.2 & §7.2).
//!
//! Uses a static balanced 3D ECEF unit-sphere K-D-Tree over the 34,298 SHA-256-pinned GeoNames
//! `cities15000` entries (`< 0.01 ms` per lookup, 0 network calls!).
//! Includes 15 km major-metro promotion (so neighborhood coordinates inside Lisbon, Innsbruck,
//! Berlin, or Amsterdam resolve both the borough AND the parent city) plus multilingual
//! DE/EN/ES/PT exonyms.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{bail, Context, Result};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};

const EARTH_RADIUS_KM: f64 = 6371.0;

#[derive(Debug, Clone)]
struct CityEntry {
    xyz: [f32; 3],
    name: String,
    ascii_name: String,
    country_code: String,
    admin1_name: String,
    country_name: String,
    population: u64,
    aliases: String,
}

#[derive(Debug, Clone)]
struct KdNode {
    city_idx: usize,
    axis: u8,
    split_val: f32,
    left: Option<u32>,
    right: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedGeo {
    /// Human-readable badge string, e.g. `"Guadalajara, Jalisco, Mexiko (Mexico)"`.
    pub display_label: String,
    /// Rich multilingual search tokens (city, metro parent, region, country, DE/EN/ES/PT exonyms).
    pub search_tokens: String,
    pub country_code: String,
}

pub struct OfflineGeoResolver {
    cities: Vec<CityEntry>,
    nodes: Vec<KdNode>,
    root: Option<u32>,
}

impl OfflineGeoResolver {
    /// Loads the offline city table from `root_dir/data/geonames/cities15000_enriched.tsv`,
    /// falling back to bundled `root_dir/assets/geonames/cities15000_enriched.tsv.gz`.
    pub fn load_from_workspace(root_dir: &Path) -> Result<Self> {
        let tsv_path = root_dir.join("data/geonames/cities15000_enriched.tsv");
        if tsv_path.exists() {
            let file = File::open(&tsv_path)
                .with_context(|| format!("Failed to open {}", tsv_path.display()))?;
            return Self::from_tsv_reader(BufReader::new(file));
        }

        let gz_path = root_dir.join("assets/geonames/cities15000_enriched.tsv.gz");
        if gz_path.exists() {
            let file = File::open(&gz_path)
                .with_context(|| format!("Failed to open {}", gz_path.display()))?;
            let decoder = GzDecoder::new(BufReader::new(file));
            return Self::from_tsv_reader(BufReader::new(decoder));
        }

        bail!(
            "Offline GeoNames city table not found under {} (run `indexer-pur setup`)",
            root_dir.display()
        )
    }

    pub fn from_tsv_reader<R: BufRead>(reader: R) -> Result<Self> {
        let mut cities = Vec::with_capacity(35_000);
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res?;
            if idx == 0 && line.starts_with("geoname_id\t") {
                continue;
            }
            if line.trim().is_empty() {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 9 {
                continue;
            }
            let Ok(lat) = cols[3].parse::<f64>() else {
                continue;
            };
            let Ok(lon) = cols[4].parse::<f64>() else {
                continue;
            };
            let population = cols[8].parse::<u64>().unwrap_or(0);
            let aliases = cols.get(9).copied().unwrap_or("").to_string();

            cities.push(CityEntry {
                xyz: lat_lon_to_ecef(lat, lon),
                name: cols[1].to_string(),
                ascii_name: cols[2].to_string(),
                country_code: cols[5].to_string(),
                admin1_name: cols[6].to_string(),
                country_name: cols[7].to_string(),
                population,
                aliases,
            });
        }

        if cities.is_empty() {
            bail!("GeoNames TSV contained 0 valid city rows");
        }

        let mut indices: Vec<usize> = (0..cities.len()).collect();
        let mut nodes = Vec::with_capacity(cities.len());
        let root = build_kdtree(&cities, &mut indices, 0, &mut nodes);

        Ok(Self {
            cities,
            nodes,
            root,
        })
    }

    pub fn city_count(&self) -> usize {
        self.cities.len()
    }

    /// Resolves `(lat, lon)` offline in `< 0.01 ms`.
    /// Returns `None` for invalid/Null-Island `(0, 0)` coordinates or points `> 150 km` from any settlement.
    pub fn resolve(&self, lat: f64, lon: f64) -> Option<ResolvedGeo> {
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }
        if lat.abs() < 0.01 && lon.abs() < 0.01 {
            return None;
        }
        let root_idx = self.root?;
        let target = lat_lon_to_ecef(lat, lon);

        // 1. Exact nearest city on the unit sphere
        let mut best_idx = 0usize;
        let mut best_dist_sq = f32::INFINITY;
        self.nearest_rec(root_idx, &target, &mut best_idx, &mut best_dist_sq);

        let max_150km_sq = km_to_chord_sq(150.0);
        if best_dist_sq > max_150km_sq {
            return None;
        }

        // 2. Check 15 km metro neighborhood for a dominant parent city (e.g. Innsbruck over Pradl, Lisbon over Arroios)
        let radius_15km_sq = km_to_chord_sq(15.0);
        let mut nearby = Vec::with_capacity(8);
        self.range_rec(root_idx, &target, radius_15km_sq, &mut nearby);

        let primary = &self.cities[best_idx];
        let metro_parent = nearby
            .into_iter()
            .filter(|&idx| idx != best_idx)
            .map(|idx| &self.cities[idx])
            .filter(|c| {
                c.country_code == primary.country_code
                    && c.population >= 50_000
                    && c.population > primary.population.saturating_mul(2)
            })
            .max_by_key(|c| c.population);

        let headline_city = match metro_parent {
            Some(parent) if parent.name != primary.name => {
                format!("{} ({})", parent.name, primary.name)
            }
            _ => primary.name.clone(),
        };

        let display_label = if primary.admin1_name.is_empty() {
            format!("{headline_city}, {}", primary.country_name)
        } else {
            format!(
                "{headline_city}, {}, {}",
                primary.admin1_name, primary.country_name
            )
        };

        let mut token_parts: Vec<String> = Vec::with_capacity(16);
        let mut push_city = |c: &CityEntry| {
            token_parts.push(c.name.clone());
            if c.ascii_name != c.name {
                token_parts.push(c.ascii_name.clone());
            }
            if !c.admin1_name.is_empty() {
                token_parts.push(c.admin1_name.clone());
                if let Some(ex) = lookup_exonyms(&c.admin1_name) {
                    token_parts.push(ex.to_string());
                }
            }
            token_parts.push(c.country_code.clone());
            token_parts.push(c.country_name.clone());
            if !c.aliases.is_empty() {
                token_parts.push(c.aliases.replace(',', " "));
            }
            if let Some(ex) = lookup_exonyms(&c.name).or_else(|| lookup_exonyms(&c.ascii_name)) {
                token_parts.push(ex.to_string());
            }
        };

        if let Some(parent) = metro_parent {
            push_city(parent);
        }
        push_city(primary);

        Some(ResolvedGeo {
            display_label,
            search_tokens: token_parts.join(" "),
            country_code: primary.country_code.clone(),
        })
    }

    fn nearest_rec(
        &self,
        node_idx: u32,
        target: &[f32; 3],
        best_idx: &mut usize,
        best_dist_sq: &mut f32,
    ) {
        let node = &self.nodes[node_idx as usize];
        let city = &self.cities[node.city_idx];
        let d_sq = dist_sq_3d(&city.xyz, target);
        if d_sq < *best_dist_sq {
            *best_dist_sq = d_sq;
            *best_idx = node.city_idx;
        }

        let axis = node.axis as usize;
        let diff = target[axis] - node.split_val;
        let (first, second) = if diff <= 0.0 {
            (node.left, node.right)
        } else {
            (node.right, node.left)
        };

        if let Some(c1) = first {
            self.nearest_rec(c1, target, best_idx, best_dist_sq);
        }
        if diff * diff <= *best_dist_sq {
            if let Some(c2) = second {
                self.nearest_rec(c2, target, best_idx, best_dist_sq);
            }
        }
    }

    fn range_rec(&self, node_idx: u32, target: &[f32; 3], radius_sq: f32, out: &mut Vec<usize>) {
        let node = &self.nodes[node_idx as usize];
        let city = &self.cities[node.city_idx];
        if dist_sq_3d(&city.xyz, target) <= radius_sq {
            out.push(node.city_idx);
        }

        let axis = node.axis as usize;
        let diff = target[axis] - node.split_val;
        if diff <= 0.0 {
            if let Some(l) = node.left {
                self.range_rec(l, target, radius_sq, out);
            }
            if diff * diff <= radius_sq {
                if let Some(r) = node.right {
                    self.range_rec(r, target, radius_sq, out);
                }
            }
        } else {
            if let Some(r) = node.right {
                self.range_rec(r, target, radius_sq, out);
            }
            if diff * diff <= radius_sq {
                if let Some(l) = node.left {
                    self.range_rec(l, target, radius_sq, out);
                }
            }
        }
    }
}

fn build_kdtree(
    cities: &[CityEntry],
    indices: &mut [usize],
    depth: usize,
    nodes: &mut Vec<KdNode>,
) -> Option<u32> {
    if indices.is_empty() {
        return None;
    }
    let axis = (depth % 3) as u8;
    let mid = indices.len() / 2;
    indices.select_nth_unstable_by(mid, |&a, &b| {
        cities[a].xyz[axis as usize].total_cmp(&cities[b].xyz[axis as usize])
    });

    let city_idx = indices[mid];
    let split_val = cities[city_idx].xyz[axis as usize];
    let node_pos = nodes.len() as u32;
    nodes.push(KdNode {
        city_idx,
        axis,
        split_val,
        left: None,
        right: None,
    });

    let (left_slice, right_with_mid) = indices.split_at_mut(mid);
    let right_slice = &mut right_with_mid[1..];

    let left_child = build_kdtree(cities, left_slice, depth + 1, nodes);
    let right_child = build_kdtree(cities, right_slice, depth + 1, nodes);
    nodes[node_pos as usize].left = left_child;
    nodes[node_pos as usize].right = right_child;
    Some(node_pos)
}

fn lat_lon_to_ecef(lat_deg: f64, lon_deg: f64) -> [f32; 3] {
    let lat = lat_deg.to_radians();
    let lon = lon_deg.to_radians();
    let cos_lat = lat.cos();
    [
        (cos_lat * lon.cos()) as f32,
        (cos_lat * lon.sin()) as f32,
        lat.sin() as f32,
    ]
}

fn km_to_chord_sq(km: f64) -> f32 {
    let half_angle = km / (2.0 * EARTH_RADIUS_KM);
    let chord = 2.0 * half_angle.sin();
    (chord * chord) as f32
}

#[inline]
fn dist_sq_3d(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// Curated DE/EN/ES/PT exonym lookup for major cities & regions where localized names differ.
fn lookup_exonyms(name: &str) -> Option<&'static str> {
    match name.to_lowercase().as_str() {
        "munich" | "münchen" => Some("München Muenchen Munich Mónico Munique"),
        "cologne" | "köln" => Some("Köln Koeln Cologne Colonia"),
        "nuremberg" | "nürnberg" => Some("Nürnberg Nuernberg Nuremberg"),
        "vienna" | "wien" => Some("Wien Vienna Viena"),
        "tyrol" | "tirol" => Some("Tirol Tyrol"),
        "bavaria" | "bayern" => Some("Bayern Bavaria Baviera"),
        "zurich" | "zürich" => Some("Zürich Zuerich Zurich Zurique"),
        "geneva" | "genève" => Some("Genf Geneva Genève Ginebra"),
        "lisbon" | "lisboa" => Some("Lissabon Lisboa Lisbon"),
        "florence" | "firenze" => Some("Florenz Firenze Florence Florencia Florença"),
        "tuscany" | "toscana" => Some("Toskana Toscana Tuscany"),
        "rome" | "roma" => Some("Rom Roma Rome"),
        "milan" | "milano" => Some("Mailand Milano Milan Milán"),
        "venice" | "venezia" => Some("Venedig Venezia Venice Venecia"),
        "naples" | "napoli" => Some("Neapel Napoli Naples Nápoles"),
        "prague" | "praha" => Some("Prag Praha Prague Praga"),
        "warsaw" | "warszawa" => Some("Warschau Warszawa Warsaw Varsovia"),
        "brussels" | "bruxelles" => Some("Brüssel Bruessel Brussels Bruxelles Bruselas"),
        "copenhagen" | "københavn" => Some("Kopenhagen Copenhagen København"),
        "athens" | "athína" => Some("Athen Athens Atenas"),
        "tokyo" => Some("Tokio Tokyo"),
        "mexico city" | "ciudad de méxico" => Some("Mexiko-Stadt Ciudad de México Mexico City CDMX"),
        "ürgüp" | "uerguep" | "nevşehir" | "nevşehir province" | "göreme" => {
            Some("Kappadokien Cappadocia Capadocia Nevsehir Urgup")
        }
        "amsterdam-centrum" => Some("Amsterdam"),
        _ => None,
    }
}

/// Deterministic Zero-LLM temporal tokens (`YYYY`, `YYYY-MM`, localized month & season names in DE/EN/ES/PT)
/// from an ISO date (`YYYY-MM-DD`). Adjusts seasons automatically for Southern Hemisphere when `lat < -15.0`.
pub fn temporal_date_tokens(date_iso: &str, lat: Option<f64>) -> String {
    let parts: Vec<&str> = date_iso.trim().split('-').collect();
    if parts.len() < 2 {
        return date_iso.to_string();
    }
    let year = parts[0];
    let Ok(month) = parts[1].parse::<u32>() else {
        return year.to_string();
    };

    let month_words = match month {
        1 => "januar january enero janeiro",
        2 => "februar february febrero fevereiro",
        3 => "märz maerz march marzo marco",
        4 => "april abril",
        5 => "mai may mayo maio",
        6 => "juni june junio junho",
        7 => "juli july julio julho",
        8 => "august agosto",
        9 => "september septiembre setembro",
        10 => "oktober october octubre outubro",
        11 => "november noviembre novembro",
        12 => "dezember december diciembre dezembro",
        _ => "",
    };

    let southern = lat.is_some_and(|l| l < -15.0);
    let season_words = match (month, southern) {
        (12 | 1 | 2, false) | (6..=8, true) => "winter invierno inverno",
        (3..=5, false) | (9..=11, true) => "frühling fruhling frühjahr fruhjahr spring primavera",
        (6..=8, false) | (12 | 1 | 2, true) => "sommer summer verano verao",
        (9..=11, false) | (3..=5, true) => "herbst autumn fall otono outono",
        _ => "",
    };

    format!("{year} {year}-{:02} {date_iso} {month_words} {season_words}", month)
}

/// Deterministic Zero-LLM country/institution hints extracted from download provenance (`WhereFroms` / `Zone.Identifier`).
pub fn provenance_domain_tokens(origin_domain: Option<&str>, urls: &[String]) -> String {
    let mut out = Vec::new();
    if let Some(dom) = origin_domain {
        out.push(dom.replace('.', " "));
        if let Some(tld) = dom.rsplit('.').next() {
            match tld {
                "mx" => out.push("mx mexiko mexico".into()),
                "pt" => out.push("pt portugal".into()),
                "es" => out.push("es spanien espana spain".into()),
                "de" => out.push("de deutschland germany".into()),
                "at" => out.push("at österreich oesterreich austria".into()),
                "ch" => out.push("ch schweiz switzerland".into()),
                "it" => out.push("it italien italy italia".into()),
                "br" => out.push("br brasilien brazil brasil".into()),
                "ar" => out.push("ar argentinien argentina".into()),
                _ => {}
            }
        }
    }
    for u in urls {
        let cleaned: String = u
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { ' ' })
            .collect();
        out.push(cleaned);
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn resolves_guadalajara_lisbon_innsbruck_florence_and_rejects_null_island() {
        let geo = OfflineGeoResolver::load_from_workspace(&repo_root()).unwrap();
        assert!(geo.city_count() > 30_000);

        let gdl = geo.resolve(20.6774, -103.3475).unwrap();
        assert!(gdl.display_label.contains("Guadalajara"));
        assert!(gdl.search_tokens.contains("Jalisco"));
        assert!(gdl.search_tokens.contains("Mexiko"));

        // Metro-parent promotion: coordinates inside Lisbon's Arroios parish MUST include Lissabon/Lisboa!
        let lis = geo.resolve(38.7223, -9.1393).unwrap();
        assert!(lis.search_tokens.contains("Lissabon"), "tokens={}", lis.search_tokens);
        assert!(lis.search_tokens.contains("Portugal"));

        // Metro-parent promotion: coordinates in Pradl MUST include Innsbruck & Österreich!
        let inn = geo.resolve(47.2692, 11.4041).unwrap();
        assert!(inn.search_tokens.contains("Innsbruck"), "tokens={}", inn.search_tokens);
        assert!(inn.search_tokens.contains("Österreich"));

        // Exonym enrichment: Florence MUST include Florenz & Italien!
        let flr = geo.resolve(43.7696, 11.2558).unwrap();
        assert!(flr.search_tokens.contains("Florenz"), "tokens={}", flr.search_tokens);
        assert!(flr.search_tokens.contains("Italien"));

        // Null-island (0, 0) and mid-Pacific Ocean must return None
        assert!(geo.resolve(0.0, 0.0).is_none());
        assert!(geo.resolve(0.0, -160.0).is_none());
    }
}
