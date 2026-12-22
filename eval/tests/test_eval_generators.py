from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path

from PIL import Image
from PIL.ExifTags import GPSTAGS, TAGS

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from format_writers import (
    build_digital_pdf,
    build_docx,
    build_pptx,
    build_scanned_image_pdf,
    build_xlsx,
    render_visual_scene_jpeg,
)
from make_messy_corpus import generate_public_benchmark
from personal_tools import cmd_assign_splits, cmd_diary_add, cmd_link_query, cmd_stats


def test_binary_formats_and_exif_gps_tags():
    dig_pdf = build_digital_pdf(["CONSTANCIA UDG 2024", "Guadalajara Jalisco"])
    assert dig_pdf.startswith(b"%PDF-1.4")
    assert b"BT" in dig_pdf and b"CONSTANCIA UDG 2024" in dig_pdf

    scan_pdf = build_scanned_image_pdf(["SCANNED RECEIPT ONLY"], seed=42)
    assert scan_pdf.startswith(b"%PDF-1.4")
    assert b"/Subtype /Image" in scan_pdf
    assert b"SCANNED RECEIPT ONLY" not in scan_pdf  # Zero text-layer leakage!

    for blob, member in (
        (build_docx(["Contrato Lisboa"]), "word/document.xml"),
        (build_xlsx([["Jahr", "Betrag"], ["2024", "420"]]), "xl/worksheets/sheet1.xml"),
        (build_pptx([["Slide Title", " Calibration"]]), "ppt/slides/slide1.xml"),
    ):
        with zipfile.ZipFile(io.BytesIO(blob)) as zf:
            assert member in zf.namelist()

    jpg = render_visual_scene_jpeg(
        "beach_sunset",
        seed=7,
        dt_original="2019:07:18 18:45:12",
        gps_lat_lon=(21.1619, -86.8515),
    )
    img = Image.open(io.BytesIO(jpg))
    exif = img.getexif()
    exif_ifd = exif.get_ifd(0x8769)
    gps_ifd = exif.get_ifd(0x8825)
    exif_named = {TAGS.get(k, k): v for k, v in exif_ifd.items()}
    gps_named = {GPSTAGS.get(k, k): v for k, v in gps_ifd.items()}

    assert exif_named["DateTimeOriginal"] == "2019:07:18 18:45:12"
    assert gps_named["GPSLatitudeRef"] == "N"
    assert gps_named["GPSLongitudeRef"] == "W"


def test_public_generator_and_personal_workflow(tmp_path: Path):
    pub_out = tmp_path / "public_mini"
    summary = generate_public_benchmark(pub_out, target_files=220)
    assert summary["total_files"] == 220
    assert summary["unique_blake3_blobs"] == 220
    assert summary["total_queries"] == 120
    assert summary["splits"] == {"dev": 30, "test": 90}

    # Test personal workflow without leaking file paths into queries.jsonl
    p_dir = tmp_path / "personal_sandbox"
    doc_a = tmp_path / "private_contract_guadalajara.pdf"
    doc_b = tmp_path / "private_contract_draft_v1.pdf"
    doc_a.write_bytes(b"final signed contract bytes")
    doc_b.write_bytes(b"draft v1 contract bytes")

    # Verify secret files are strictly blocked
    secret_pem = tmp_path / "id_ed25519.pem"
    secret_pem.write_bytes(b"-----BEGIN PRIVATE KEY-----")
    import pytest
    from personal_tools import hash_file_blake3
    with pytest.raises(RuntimeError):
        hash_file_blake3(secret_pem)

    # Bypass git check-ignore only because tmp_path is outside the git repository
    import personal_tools
    orig_check = personal_tools.ensure_gitignored
    personal_tools.ensure_gitignored = lambda _: None
    try:
        did = cmd_diary_add(p_dir, "Mietvertrag Mexiko", "de", "cross_lingual", "")
        cmd_link_query(
            personal_dir=p_dir,
            query="Mietvertrag Mexiko",
            lang="de",
            primary_slice="cross_lingual",
            extra_slices=[],
            source="memory_diary",
            grade2_paths=[doc_a],
            grade1_paths=[doc_b],
            diary_id=did,
        )
        for idx in range(3):
            extra_doc = tmp_path / f"doc_{idx}.txt"
            extra_doc.write_text(f"extra {idx}")
            cmd_link_query(
                personal_dir=p_dir,
                query=f"Notiz {idx}",
                lang="de",
                primary_slice="cross_lingual",
                extra_slices=[],
                source="flashcard_5s",
                grade2_paths=[extra_doc],
                grade1_paths=[],
            )
        splits = cmd_assign_splits(p_dir, dev_ratio=0.25)
        assert splits["dev"] == 1 and splits["test"] == 3
        st = cmd_stats(p_dir)
        assert st["total"] == 4 and st["pending_diary"] == 0

        raw_queries_text = (p_dir / "queries.jsonl").read_text(encoding="utf-8")
        assert "private_contract_guadalajara.pdf" not in raw_queries_text
        first_q = json.loads(raw_queries_text.splitlines()[0])
        assert len(first_q["qrels"]) == 2
    finally:
        personal_tools.ensure_gitignored = orig_check


def test_scoped_queries_repeat_dev_with_the_primary_folder(tmp_path):
    from make_messy_corpus import write_scoped_queries
    from public_scenarios import build_all_120_scenarios

    public = Path(__file__).resolve().parent.parent / "public"
    scenarios = build_all_120_scenarios()
    out = tmp_path / "scoped.jsonl"
    assert write_scoped_queries(public / "queries.jsonl", scenarios, out) == 30

    rel_of = {bp.doc_id: bp.rel_path for sc in scenarios for bp in [sc.primary_doc, *sc.secondary_docs]}
    originals = {r["query_id"]: r for r in map(json.loads, (public / "queries.jsonl").open(encoding="utf-8"))}
    for rec in map(json.loads, out.open(encoding="utf-8")):
        orig = originals[rec["query_id"].replace("pub_sc_", "pub_", 1)]
        assert rec["split"] == "dev" and rec["primary_slice"] == "scoped"
        assert (rec["query"], rec["qrels"]) == (orig["query"], orig["qrels"]), "only the scope may differ"
        primary = next(q["doc_id"] for q in rec["qrels"] if q["grade"] == 2)
        assert rel_of[primary].startswith(rec["scope"][0] + "/")
    # The committed file is exactly what the generator writes.
    assert out.read_text(encoding="utf-8") == (public / "queries_scoped.jsonl").read_text(encoding="utf-8")
