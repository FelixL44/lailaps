# GeoNames Offline City Table Attribution

`cities15000_enriched.tsv.gz` is deterministically derived from the [GeoNames](https://www.geonames.org/) geographical database (`cities15000.zip`, `admin1CodesASCII.txt`, `countryInfo.txt`), containing populated places with population > 15,000 or administrative capitals (34,298 entries).

- **Source:** https://www.geonames.org/ (`https://download.geonames.org/export/dump/`)
- **License:** Creative Commons Attribution 4.0 International ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/))
- **Purpose in `indexer-pur`:** 100% offline EXIF GPS reverse geocoding (`< 0.1 ms`, zero network calls at runtime) resolving coordinates to city, region (`admin1`), and multilingual country names (DE/EN/ES/PT).
