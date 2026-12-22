#!/usr/bin/env python3
"""Deterministic synthetic public benchmark generator (`eval/public/`, FEL-196).

Creates ~3,000 realistically messy multilingual files (DE/EN/ES/PT) across digital PDFs,
0-text-layer scanned PDFs, `.docx`/`.xlsx`/`.pptx`, Markdown/HTML/code, photographed documents,
and visual JPEG photos (with real binary EXIF `DateTimeOriginal` & `GPSInfo`, lying bulk-copy
`mtime` timestamps, and OS download provenance), together with 120 stratified queries
(`30 dev / 90 test` across the 6 mandatory evaluation slices).
"""

from __future__ import annotations

import argparse
import json
import random
import shutil
import time
from collections import Counter
from pathlib import Path, PurePosixPath

import blake3

from format_writers import (
    apply_mtime_and_provenance,
    build_digital_pdf,
    build_docx,
    build_pptx,
    build_scanned_image_pdf,
    build_xlsx,
    render_doc_photo_jpeg,
    render_visual_scene_jpeg,
)
from public_scenarios import LYING_COPY_MTIME, DocBlueprint, build_all_120_scenarios

MASTER_SEED = 20270131

DISTRACTOR_FOLDERS_DOCS = [
    "Downloads",
    "Documents/Uni_Ausland",
    "Documents/Steuern_Finanzen",
    "Documents/Vertraege_Wohnen",
    "Documents/Arbeit_Bewerbung",
    "Documents/Gesundheit",
    "Documents/Reisen",
    "Documents/Chaos_Ablage",
    "Documents/Notizen_Privat",
    "Projects/search-engine/docs",
    "Projects/webapp-frontend/docs",
]

DISTRACTOR_FOLDERS_PHOTOS = [
    "Photos/Familie_Unsortiert",
    "Photos/Handy_Backup_Kopiert_2026",
    "Photos/Urlaub_Mix_Archiv",
    "Downloads",
]

DISTRACTOR_CITIES_GPS: list[tuple[str, tuple[float, float]]] = [
    ("Berlin", (52.5200, 13.4050)),
    ("Hamburg", (53.5511, 9.9937)),
    ("Koeln", (50.9375, 6.9603)),
    ("Zuerich", (47.3769, 8.5417)),
    ("Wien", (48.2082, 16.3738)),
    ("Madrid", (40.4168, -3.7038)),
    ("Sevilla", (37.3891, -5.9845)),
    ("Monterrey", (25.6866, -100.3161)),
    ("Porto", (41.1579, -8.6291)),
    ("Coimbra", (40.2033, -8.4103)),
    ("Mailand", (45.4642, 9.1900)),
    ("Paris", (48.8566, 2.3522)),
    ("Prag", (50.0755, 14.4378)),
    ("London", (51.5072, -0.1276)),
]

DISTRACTOR_TOPICS = [
    ("de", "Allgemeine Vorlesungsankündigung und Seminarplan", "Universität Fakultät Informatik Semesterübersicht Übungsgruppen Anmeldung bis Freitag."),
    ("de", "Monatliche Kontoauszug-Übersicht und Kartenzahlungen", "Girokonto Buchungsposten Supermarkt Drogerie Lastschrift Dauerauftrag Saldo."),
    ("de", "Wartungshinweis der Hausverwaltung zur Tiefgarage", "Reinigung der Stellplätze und Prüfung der Brandschutztüren im Untergeschoss."),
    ("es", "Circular informativa de biblioteca universitaria", "Horario especial de prestamo de libros durante el periodo de examenes ordinarios."),
    ("es", "Factura mensual de servicio de internet fibra optica", "Resumen de consumo mensual velocidad simetrica cuota fija impuestos incluidos."),
    ("pt", "Aviso de manutencao da rede de abastecimento urbano", "Interrupcao temporaria programada na rua principal durante a madrugada."),
    ("pt", "Calendario academico de avaliacoes e epoca de recurso", "Inscricao obrigatoria na secretaria virtual ate cinco dias antes da prova."),
    ("en", "Weekly engineering sprint standup notes and backlog grooming", "Reviewed CI build times, dependency updates, and benchmark regression thresholds."),
    ("en", "Cloud hosting monthly usage invoice for object storage buckets", "Standard archival tier storage GB-month and egress transfer summary."),
    ("de", "Rezeptsammlung für schnelle Pasta und Gemüsesuppe", "Zwiebeln Knoblauch Olivenöl Tomaten Basilikum zwanzig Minuten köcheln lassen."),
]


def _render_blueprint_bytes(bp: DocBlueprint, seed: int) -> bytes:
    if bp.kind == "digital_pdf":
        return build_digital_pdf(bp.lines, bp.pdf_creation_compact)
    if bp.kind == "scan_pdf":
        return build_scanned_image_pdf(bp.lines, seed=seed, creation_date_compact=bp.pdf_creation_compact)
    if bp.kind == "docx":
        return build_docx(bp.lines)
    if bp.kind == "xlsx":
        rows = bp.table_rows if bp.table_rows else [line.split(" | ") for line in bp.lines]
        return build_xlsx(rows)
    if bp.kind == "pptx":
        return build_pptx([bp.lines])
    if bp.kind == "text":
        return ("\n".join(bp.lines) + "\n").encode("utf-8")
    if bp.kind == "doc_photo":
        return render_doc_photo_jpeg(bp.lines, seed=seed, dt_original=bp.exif_dt, gps_lat_lon=bp.exif_gps)
    if bp.kind == "visual_photo":
        return render_visual_scene_jpeg(bp.scene_kind, seed=seed, dt_original=bp.exif_dt, gps_lat_lon=bp.exif_gps)
    raise ValueError(f"Unsupported blueprint kind: {bp.kind}")


def generate_public_benchmark(out_dir: Path, target_files: int = 3000) -> dict:
    t0 = time.time()
    corpus_dir = out_dir / "corpus"
    if corpus_dir.exists():
        shutil.rmtree(corpus_dir)
    corpus_dir.mkdir(parents=True, exist_ok=True)

    scenarios = build_all_120_scenarios()
    doc_hashes: dict[str, str] = {}
    used_rel_paths: set[str] = set()
    format_counts: Counter[str] = Counter()

    def write_blueprint(bp: DocBlueprint, seed: int) -> str:
        if bp.rel_path in used_rel_paths:
            raise RuntimeError(f"Duplicate relative path in scenarios: {bp.rel_path}")
        used_rel_paths.add(bp.rel_path)

        full_path = corpus_dir / bp.rel_path
        full_path.parent.mkdir(parents=True, exist_ok=True)
        raw_bytes = _render_blueprint_bytes(bp, seed=seed)
        full_path.write_bytes(raw_bytes)
        apply_mtime_and_provenance(full_path, bp.mtime_epoch, bp.where_from_url)

        digest = blake3.blake3(raw_bytes).hexdigest()
        doc_hashes[bp.doc_id] = digest
        format_counts[bp.kind] += 1
        return digest

    # 1. Materialize all 120 primary (grade=2) and secondary (grade=1) ground-truth files
    seed_counter = MASTER_SEED
    for sc in scenarios:
        seed_counter += 1
        write_blueprint(sc.primary_doc, seed=seed_counter)
        for sec in sc.secondary_docs:
            seed_counter += 1
            write_blueprint(sec, seed=seed_counter)

    # 2. Fill remaining corpus up to `target_files` with realistic messy distractors & photos
    rng = random.Random(MASTER_SEED + 999)
    remaining = max(0, target_files - len(used_rel_paths))
    num_photo_distractors = int(remaining * 0.28)
    num_doc_distractors = remaining - num_photo_distractors

    # 2a. Distractor documents (digital PDFs, DOCX, XLSX, PPTX, MD, TXT, HTML, code, plus a few scan PDFs)
    for i in range(num_doc_distractors):
        folder = DISTRACTOR_FOLDERS_DOCS[i % len(DISTRACTOR_FOLDERS_DOCS)]
        lang, title, body = DISTRACTOR_TOPICS[i % len(DISTRACTOR_TOPICS)]
        year = 2018 + (i % 8)
        month = 1 + (i % 12)
        day = 1 + (i % 27)
        ref_code = f"REF-{year}-{10000 + i}"

        roll = i % 20
        if roll < 8:
            kind = "digital_pdf"
            fname = f"scan_{2000 + i:04d}.pdf" if (i % 3 == 0) else f"unterlage_{lang}_{year}_{i:04d}.pdf"
        elif roll < 11:
            kind = "docx"
            fname = f"notiz_entwurf_{i:04d}.docx"
        elif roll == 11:
            kind = "xlsx"
            fname = f"tabelle_export_{i:04d}.xlsx"
        elif roll == 12:
            kind = "pptx"
            fname = f"folien_status_{i:04d}.pptx"
        elif roll == 13 and i < 60:
            kind = "scan_pdf"
            fname = f"scan_archiv_{i:04d}.pdf"
        elif roll < 17:
            kind = "text"
            fname = f"memo_{year}_{i:04d}.md"
        elif roll == 17:
            kind = "text"
            fname = f"saved_page_{i:04d}.html"
        else:
            kind = "text"
            ext = (".rs", ".py", ".ts", ".toml")[i % 4]
            fname = f"module_helper_{i:04d}{ext}"

        rel_path = f"{folder}/{fname}"
        lines = [
            f"{title} ({ref_code})",
            f"Datum: {day:02d}.{month:02d}.{year} | Sprache: {lang.upper()}",
            body,
            f"Interne Vorgangsnummer {ref_code} - Archivkopie Abschnitt {i % 17 + 1}.",
        ]
        # 70% get lying bulk-copy mtime (2026-11-28), 30% get realistic historical mtime
        mtime = (
            LYING_COPY_MTIME
            if (i % 10 < 7)
            else 1546300800.0 + ((i * 86400 * 3) % (7 * 365 * 86400))
        )
        bp = DocBlueprint(
            doc_id=f"dist_doc_{i:04d}",
            rel_path=rel_path,
            kind=kind,
            lines=lines,
            mtime_epoch=mtime,
            pdf_creation_compact=f"{year}{month:02d}{day:02d}091500",
        )
        write_blueprint(bp, seed=MASTER_SEED + 10_000 + i)

    # 2b. Distractor photos (opaque IMG_ / DSC_ names, EXIF GPS/dates, lying mtimes)
    for j in range(num_photo_distractors):
        folder = DISTRACTOR_FOLDERS_PHOTOS[j % len(DISTRACTOR_FOLDERS_PHOTOS)]
        prefix = "IMG" if (j % 2 == 0) else "DSC"
        fname = f"{prefix}_{6000 + j:04d}.jpg"
        rel_path = f"{folder}/{fname}"

        year = 2017 + (j % 9)
        month = 1 + ((j * 3) % 12)
        day = 1 + ((j * 5) % 27)
        hour = 8 + (j % 13)
        exif_dt = f"{year}:{month:02d}:{day:02d} {hour:02d}:{(j * 7) % 60:02d}:15"
        _, gps = DISTRACTOR_CITIES_GPS[j % len(DISTRACTOR_CITIES_GPS)]
        jitter_gps = (gps[0] + rng.uniform(-0.02, 0.02), gps[1] + rng.uniform(-0.02, 0.02))

        bp = DocBlueprint(
            doc_id=f"dist_photo_{j:04d}",
            rel_path=rel_path,
            kind="visual_photo",
            scene_kind="distractor",
            mtime_epoch=LYING_COPY_MTIME if (j % 10 < 8) else 1609459200.0 + j * 3600,
            exif_dt=exif_dt,
            exif_gps=jitter_gps,
        )
        write_blueprint(bp, seed=MASTER_SEED + 50_000 + j)

    # Verify zero accidental BLAKE3 hash collisions across all generated files
    unique_hashes = set(doc_hashes.values())
    if len(unique_hashes) != len(doc_hashes):
        raise RuntimeError(
            f"BLAKE3 collision detected in synthetic corpus: {len(unique_hashes)} unique vs {len(doc_hashes)} total"
        )

    # 3. Write `queries.jsonl` referencing `content_blake3` + graded relevance (2 and 1)
    queries_path = out_dir / "queries.jsonl"
    split_counts: Counter[str] = Counter()
    slice_counts: Counter[str] = Counter()

    with open(queries_path, "w", encoding="utf-8") as qf:
        for sc in scenarios:
            qrels = [
                {
                    "content_blake3": doc_hashes[sc.primary_doc.doc_id],
                    "grade": 2,
                    "doc_id": sc.primary_doc.doc_id,
                }
            ]
            for sec in sc.secondary_docs:
                qrels.append(
                    {
                        "content_blake3": doc_hashes[sec.doc_id],
                        "grade": 1,
                        "doc_id": sec.doc_id,
                    }
                )
            record = {
                "query_id": sc.query_id,
                "split": sc.split,
                "query": sc.query,
                "query_lang": sc.query_lang,
                "primary_slice": sc.primary_slice,
                "slices": sc.extra_slices,
                "source": "synthetic_public",
                "qrels": qrels,
            }
            qf.write(json.dumps(record, ensure_ascii=False) + "\n")
            split_counts[sc.split] += 1
            slice_counts[sc.primary_slice] += 1

    write_scoped_queries(queries_path, scenarios, out_dir / "queries_scoped.jsonl")

    elapsed = round(time.time() - t0, 2)
    summary = {
        "generator_seed": MASTER_SEED,
        "total_files": len(used_rel_paths),
        "unique_blake3_blobs": len(unique_hashes),
        "total_queries": len(scenarios),
        "splits": dict(split_counts),
        "primary_slices": dict(slice_counts),
        "formats": dict(format_counts),
    }
    summary_path = out_dir / "corpus_summary.json"
    summary_path.write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(
        f"==> Generated {summary['total_files']} messy files and {summary['total_queries']} queries "
        f"in {elapsed:.2f}s -> {corpus_dir}"
    )
    return summary


def write_scoped_queries(queries_path: Path, scenarios: list, out_path: Path) -> int:
    """`scoped` slice (FEL-230): every `dev` query again, restricted to the folder of its primary
    target (subfolders included). Same texts and qrels as the originals, so the hybrid dev
    calibration fitted on this file is the same as on `queries.jsonl`; the only variable is the
    scope. A separate file, so the originals never enter the calibration twice."""
    folder_of = {}
    for sc in scenarios:
        for bp in [sc.primary_doc, *sc.secondary_docs]:
            folder_of[bp.doc_id] = PurePosixPath(bp.rel_path).parent
    n = 0
    with open(queries_path, encoding="utf-8") as qf, open(out_path, "w", encoding="utf-8") as out:
        for line in qf:
            rec = json.loads(line)
            if rec["split"] != "dev":
                continue
            primary = next(q["doc_id"] for q in rec["qrels"] if q["grade"] == 2)
            scope = folder_of[primary]
            if str(scope) == ".":
                raise RuntimeError(f"{rec['query_id']}: primary target sits in the corpus root, no folder to scope to")
            orig = rec["primary_slice"]
            rec["query_id"] = rec["query_id"].replace("pub_", "pub_sc_", 1)
            rec["primary_slice"] = "scoped"
            rec["slices"] = [orig, *[s for s in rec["slices"] if s != orig]]
            rec["scope"] = [str(scope)]
            out.write(json.dumps(rec, ensure_ascii=False) + "\n")
            n += 1
    return n


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate reproducible synthetic messy benchmark.")
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path(__file__).resolve().parent / "public",
        help="Output benchmark directory (default: eval/public)",
    )
    parser.add_argument(
        "--target-files",
        type=int,
        default=3000,
        help="Total number of synthetic files/photos to generate (default: 3000)",
    )
    parser.add_argument(
        "--scoped-only",
        action="store_true",
        help="Only (re)write queries_scoped.jsonl from the existing queries.jsonl (no corpus rebuild)",
    )
    args = parser.parse_args()
    if args.scoped_only:
        n = write_scoped_queries(
            args.out_dir / "queries.jsonl", build_all_120_scenarios(), args.out_dir / "queries_scoped.jsonl"
        )
        print(f"==> Wrote {n} scoped dev queries -> {args.out_dir / 'queries_scoped.jsonl'}")
        return
    generate_public_benchmark(args.out_dir, target_files=args.target_files)


if __name__ == "__main__":
    main()
