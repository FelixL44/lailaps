"""Deterministic binary file writers for the public synthetic benchmark (`eval/public/`).

Generates genuine binary formats (digital PDFs with WinAnsi text streams, 0-text-layer scanned
PDFs with embedded JPEG XObjects, Office OpenXML `.docx`/`.xlsx`/`.pptx`, and JPEGs with
standards-compliant binary EXIF `DateTimeOriginal` and `GPSInfo` tags) plus OS provenance
(`com.apple.metadata:kMDItemWhereFroms` on macOS / `:Zone.Identifier` on Windows NTFS).
"""

from __future__ import annotations

import ctypes
import ctypes.util
import io
import math
import os
import random
import struct
import sys
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape as xml_escape

from PIL import Image, ImageDraw, ImageFont

FIXED_ZIP_DT = (2025, 1, 1, 0, 0, 0)


def _pdf_escape_winansi(text: str) -> bytes:
    encoded = text.encode("cp1252", errors="replace")
    out = bytearray()
    for b in encoded:
        if b in (0x28, 0x29, 0x5C):  # '(', ')', '\\'
            out.append(0x5C)
        out.append(b)
    return bytes(out)


def _assemble_pdf(objects: list[bytes]) -> bytes:
    buf = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets: list[int] = []
    for idx, obj_body in enumerate(objects, start=1):
        offsets.append(len(buf))
        buf.extend(f"{idx} 0 obj\n".encode("ascii"))
        buf.extend(obj_body)
        if not obj_body.endswith(b"\n"):
            buf.extend(b"\n")
        buf.extend(b"endobj\n")

    xref_pos = len(buf)
    count = len(objects) + 1
    buf.extend(f"xref\n0 {count}\n".encode("ascii"))
    buf.extend(b"0000000000 65535 f \n")
    for off in offsets:
        buf.extend(f"{off:010d} 00000 n \n".encode("ascii"))

    buf.extend(
        f"trailer\n<< /Size {count} /Root 1 0 R /Info {len(objects)} 0 R >>\n"
        f"startxref\n{xref_pos}\n%%EOF\n".encode("ascii")
    )
    return bytes(buf)


def build_digital_pdf(lines: list[str], creation_date_compact: str = "20240815103000") -> bytes:
    """Builds a valid PDF 1.4 with a genuine searchable Helvetica WinAnsi text stream."""
    stream_cmds = [b"BT", b"/F1 11 Tf", b"50 780 Td", b"15 TL"]
    for i, raw_line in enumerate(lines[:46]):
        escaped = _pdf_escape_winansi(raw_line)
        if i == 0:
            stream_cmds.append(b"(" + escaped + b") Tj")
        else:
            stream_cmds.append(b"T* (" + escaped + b") Tj")
    stream_cmds.append(b"ET")
    stream_data = b"\n".join(stream_cmds)

    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
            b"/Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
        ),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        f"<< /Length {len(stream_data)} >>\nstream\n".encode("ascii")
        + stream_data
        + b"\nendstream",
        f"<< /Producer (indexer-pur-synthetic) /CreationDate (D:{creation_date_compact}Z) >>".encode(
            "ascii"
        ),
    ]
    return _assemble_pdf(objects)


def _load_font(size: int) -> ImageFont.ImageFont | ImageFont.FreeTypeFont:
    try:
        return ImageFont.load_default(size=size)
    except TypeError:
        return ImageFont.load_default()


def build_scanned_image_pdf(
    lines: list[str],
    seed: int,
    creation_date_compact: str = "20240815103000",
) -> bytes:
    """Builds an image-only scanned PDF with ZERO text-layer characters (`< 50` chars -> forces OCR)."""
    rng = random.Random(seed)
    width, height = 960, 1360
    paper_tone = rng.randint(242, 250)
    img = Image.new("RGB", (width, height), (paper_tone, paper_tone - 2, paper_tone - 6))
    draw = ImageDraw.Draw(img)

    # Subtle scan border & header rule
    draw.rectangle([28, 28, width - 28, height - 28], outline=(205, 202, 196), width=2)
    title_font = _load_font(26)
    body_font = _load_font(21)

    y = 74
    for idx, line in enumerate(lines[:34]):
        font = title_font if idx == 0 else body_font
        ink = (22, 24, 28) if idx > 0 else (15, 32, 68)
        draw.text((68, y), line, fill=ink, font=font)
        y += 38 if idx == 0 else 32
        if idx == 0:
            draw.line([(68, y - 6), (width - 68, y - 6)], fill=(150, 155, 165), width=2)
            y += 10

    angle = rng.uniform(-0.9, 0.9)
    rotated = img.rotate(angle, resample=Image.Resampling.BICUBIC, fillcolor=(232, 230, 226))
    jpg_buf = io.BytesIO()
    rotated.save(jpg_buf, format="JPEG", quality=86)
    jpg_bytes = jpg_buf.getvalue()

    content_stream = b"q\n595 0 0 842 0 0 cm\n/Im0 Do\nQ"
    img_obj = (
        f"<< /Type /XObject /Subtype /Image /Width {width} /Height {height} "
        f"/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {len(jpg_bytes)} >>\n"
        f"stream\n"
    ).encode("ascii") + jpg_bytes + b"\nendstream"

    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
            b"/Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>"
        ),
        img_obj,
        f"<< /Length {len(content_stream)} >>\nstream\n".encode("ascii")
        + content_stream
        + b"\nendstream",
        f"<< /Producer (scanner-flatbed-300dpi) /CreationDate (D:{creation_date_compact}Z) >>".encode(
            "ascii"
        ),
    ]
    return _assemble_pdf(objects)


def _zip_write_deterministic(zf: zipfile.ZipFile, arcname: str, data: str | bytes) -> None:
    zi = zipfile.ZipInfo(filename=arcname, date_time=FIXED_ZIP_DT)
    zi.compress_type = zipfile.ZIP_DEFLATED
    zi.external_attr = 0o644 << 16
    raw = data.encode("utf-8") if isinstance(data, str) else data
    zf.writestr(zi, raw)


def build_docx(paragraphs: list[str]) -> bytes:
    """Builds a minimal standards-compliant Office OpenXML `.docx` document."""
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        "</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
        'Target="word/document.xml"/>'
        "</Relationships>"
    )
    p_xml = "".join(
        f"<w:p><w:r><w:t>{xml_escape(p)}</w:t></w:r></w:p>" for p in paragraphs
    )
    doc_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        f"<w:body>{p_xml}</w:body></w:document>"
    )
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        _zip_write_deterministic(zf, "[Content_Types].xml", content_types)
        _zip_write_deterministic(zf, "_rels/.rels", rels)
        _zip_write_deterministic(zf, "word/document.xml", doc_xml)
    return buf.getvalue()


def build_xlsx(rows: list[list[str]]) -> bytes:
    """Builds a minimal standards-compliant Office OpenXML `.xlsx` workbook."""
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/xl/workbook.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
        '<Override PartName="/xl/worksheets/sheet1.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
        "</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
        'Target="xl/workbook.xml"/>'
        "</Relationships>"
    )
    wb_rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" '
        'Target="worksheets/sheet1.xml"/>'
        "</Relationships>"
    )
    wb_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">'
        '<sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>'
    )
    row_xml_parts = []
    for r_idx, row in enumerate(rows, start=1):
        cells = []
        for c_idx, val in enumerate(row):
            col_letter = chr(ord("A") + (c_idx % 26))
            cells.append(
                f'<c r="{col_letter}{r_idx}" t="inlineStr"><is><t>{xml_escape(val)}</t></is></c>'
            )
        row_xml_parts.append(f'<row r="{r_idx}">{"".join(cells)}</row>')
    sheet_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
        f'<sheetData>{"".join(row_xml_parts)}</sheetData></worksheet>'
    )
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        _zip_write_deterministic(zf, "[Content_Types].xml", content_types)
        _zip_write_deterministic(zf, "_rels/.rels", rels)
        _zip_write_deterministic(zf, "xl/_rels/workbook.xml.rels", wb_rels)
        _zip_write_deterministic(zf, "xl/workbook.xml", wb_xml)
        _zip_write_deterministic(zf, "xl/worksheets/sheet1.xml", sheet_xml)
    return buf.getvalue()


def build_pptx(slides: list[list[str]]) -> bytes:
    """Builds a minimal standards-compliant Office OpenXML `.pptx` presentation."""
    overrides = "".join(
        f'<Override PartName="/ppt/slides/slide{i}.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>'
        for i in range(1, len(slides) + 1)
    )
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/ppt/presentation.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>'
        f"{overrides}</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
        'Target="ppt/presentation.xml"/>'
        "</Relationships>"
    )
    pres_rels = "".join(
        f'<Relationship Id="rId{i}" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" '
        f'Target="slides/slide{i}.xml"/>'
        for i in range(1, len(slides) + 1)
    )
    sld_ids = "".join(
        f'<p:sldId id="{255 + i}" r:id="rId{i}"/>' for i in range(1, len(slides) + 1)
    )
    pres_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
        'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">'
        f"<p:sldIdLst>{sld_ids}</p:sldIdLst></p:presentation>"
    )

    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        _zip_write_deterministic(zf, "[Content_Types].xml", content_types)
        _zip_write_deterministic(zf, "_rels/.rels", rels)
        _zip_write_deterministic(
            zf,
            "ppt/_rels/presentation.xml.rels",
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f"{pres_rels}</Relationships>",
        )
        _zip_write_deterministic(zf, "ppt/presentation.xml", pres_xml)
        for idx, lines in enumerate(slides, start=1):
            paras = "".join(
                f"<a:p><a:r><a:t>{xml_escape(line)}</a:t></a:r></a:p>" for line in lines
            )
            slide_xml = (
                '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
                '<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
                'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">'
                "<p:cSld><p:spTree><p:sp><p:txBody>"
                f"{paras}</p:txBody></p:sp></p:spTree></p:cSld></p:sld>"
            )
            _zip_write_deterministic(zf, f"ppt/slides/slide{idx}.xml", slide_xml)
    return buf.getvalue()


def _deg_to_dms_rationals(deg_abs: float) -> bytes:
    d = int(deg_abs)
    rem = (deg_abs - d) * 60.0
    m = int(rem)
    s_num = int(round((rem - m) * 60.0 * 10000))
    return struct.pack("<6I", d, 1, m, 1, s_num, 10000)


def build_exif_bytes(
    dt_original: str | None = None,
    gps_lat_lon: tuple[float, float] | None = None,
) -> bytes:
    """Builds a valid binary `Exif\\x00\\x00` TIFF payload with `DateTimeOriginal` and `GPSInfo`."""
    if not dt_original and not gps_lat_lon:
        return b""

    # Little-endian TIFF header at offset 0 (after 'Exif\x00\x00')
    # IFD0 starts at offset 8
    ifd0_entries: list[tuple[int, int, int, bytes]] = []
    extra_blocks = bytearray()

    # Reserve IFD0 space: 2 (count) + N*12 + 4 (next_ifd=0)
    num_ifd0 = 1 + (1 if dt_original else 0) + (1 if gps_lat_lon else 0)
    base_data_offset = 8 + 2 + num_ifd0 * 12 + 4

    def alloc(blob: bytes) -> int:
        off = base_data_offset + len(extra_blocks)
        extra_blocks.extend(blob)
        if len(extra_blocks) % 2 == 1:
            extra_blocks.append(0)
        return off

    # Old project name, also in the PDF /Producer above: the qrels refer to these files by hash.
    make_bytes = b"IndexerPurCam\x00"
    make_off = alloc(make_bytes)
    ifd0_entries.append((0x010F, 2, len(make_bytes), struct.pack("<I", make_off)))

    if dt_original:
        dt_bytes = dt_original.encode("ascii")[:19] + b"\x00"
        # Exif SubIFD: 2 entries (DateTimeOriginal 0x9003, DateTimeDigitized 0x9004)
        dt_val_off = base_data_offset + len(extra_blocks) + (2 + 2 * 12 + 4)
        exif_ifd = bytearray()
        exif_ifd.extend(struct.pack("<H", 2))
        exif_ifd.extend(struct.pack("<HHII", 0x9003, 2, len(dt_bytes), dt_val_off))
        exif_ifd.extend(struct.pack("<HHII", 0x9004, 2, len(dt_bytes), dt_val_off))
        exif_ifd.extend(struct.pack("<I", 0))
        exif_ifd.extend(dt_bytes)
        exif_ifd_off = alloc(bytes(exif_ifd))
        ifd0_entries.append((0x8769, 4, 1, struct.pack("<I", exif_ifd_off)))

    if gps_lat_lon:
        lat, lon = gps_lat_lon
        lat_ref = (b"N\x00\x00\x00" if lat >= 0 else b"S\x00\x00\x00")
        lon_ref = (b"E\x00\x00\x00" if lon >= 0 else b"W\x00\x00\x00")
        lat_rat = _deg_to_dms_rationals(abs(lat))
        lon_rat = _deg_to_dms_rationals(abs(lon))

        gps_ifd_size = 2 + 5 * 12 + 4
        gps_start = base_data_offset + len(extra_blocks)
        lat_off = gps_start + gps_ifd_size
        lon_off = lat_off + 24

        gps_ifd = bytearray()
        gps_ifd.extend(struct.pack("<H", 5))
        gps_ifd.extend(struct.pack("<HHI4s", 0x0000, 1, 4, b"\x02\x03\x00\x00"))
        gps_ifd.extend(struct.pack("<HHI4s", 0x0001, 2, 2, lat_ref))
        gps_ifd.extend(struct.pack("<HHII", 0x0002, 5, 3, lat_off))
        gps_ifd.extend(struct.pack("<HHI4s", 0x0003, 2, 2, lon_ref))
        gps_ifd.extend(struct.pack("<HHII", 0x0004, 5, 3, lon_off))
        gps_ifd.extend(struct.pack("<I", 0))
        gps_ifd.extend(lat_rat)
        gps_ifd.extend(lon_rat)

        gps_ifd_off = alloc(bytes(gps_ifd))
        ifd0_entries.append((0x8825, 4, 1, struct.pack("<I", gps_ifd_off)))

    ifd0_entries.sort(key=lambda e: e[0])
    tiff = bytearray(b"II\x2a\x00\x08\x00\x00\x00")
    tiff.extend(struct.pack("<H", len(ifd0_entries)))
    for tag, typ, cnt, val4 in ifd0_entries:
        tiff.extend(struct.pack("<HHI", tag, typ, cnt))
        tiff.extend(val4)
    tiff.extend(struct.pack("<I", 0))
    tiff.extend(extra_blocks)
    return b"Exif\x00\x00" + bytes(tiff)


def _save_jpeg_with_exif(
    img: Image.Image,
    dt_original: str | None,
    gps_lat_lon: tuple[float, float] | None,
    quality: int = 86,
) -> bytes:
    buf = io.BytesIO()
    exif = build_exif_bytes(dt_original, gps_lat_lon)
    if exif:
        img.save(buf, format="JPEG", quality=quality, exif=exif)
    else:
        img.save(buf, format="JPEG", quality=quality)
    return buf.getvalue()


def render_doc_photo_jpeg(
    lines: list[str],
    seed: int,
    dt_original: str | None = None,
    gps_lat_lon: tuple[float, float] | None = None,
) -> bytes:
    """Renders a document/receipt/card photographed on a wooden table (`>= 15` OCR words)."""
    rng = random.Random(seed)
    w, h = 920, 1120
    # Warm wooden desk background with grain lines
    desk_r = rng.randint(128, 152)
    img = Image.new("RGB", (w, h), (desk_r, int(desk_r * 0.72), int(desk_r * 0.46)))
    draw = ImageDraw.Draw(img)
    for y_grain in range(0, h, 14):
        shade = rng.randint(-10, 10)
        draw.line(
            [(0, y_grain), (w, y_grain + rng.randint(-4, 4))],
            fill=(desk_r + shade, int(desk_r * 0.72) + shade, int(desk_r * 0.46) + shade),
            width=3,
        )

    # Paper sheet card in center
    paper = Image.new("RGB", (760, 940), (248, 246, 240))
    pdraw = ImageDraw.Draw(paper)
    pdraw.rectangle([16, 16, 744, 924], outline=(195, 192, 184), width=2)
    h_font = _load_font(25)
    b_font = _load_font(20)
    y = 48
    for idx, line in enumerate(lines[:24]):
        pdraw.text((42, y), line, fill=(18, 22, 30), font=h_font if idx == 0 else b_font)
        y += 36 if idx == 0 else 31

    tilted = paper.rotate(rng.uniform(-2.0, 2.0), resample=Image.Resampling.BICUBIC, expand=True)
    ox = max(10, (w - tilted.width) // 2)
    oy = max(10, (h - tilted.height) // 2)
    img.paste(tilted, (ox, oy))
    return _save_jpeg_with_exif(img, dt_original, gps_lat_lon, quality=88)


def render_visual_scene_jpeg(
    scene_kind: str,
    seed: int,
    dt_original: str | None = None,
    gps_lat_lon: tuple[float, float] | None = None,
) -> bytes:
    """Renders 384x384 synthetic visual photos with zero text for `photos_visual` & `temporal_and_geo`."""
    rng = random.Random(seed)
    s = 384
    img = Image.new("RGB", (s, s), (180, 210, 240))
    d = ImageDraw.Draw(img)

    def sky_gradient(top: tuple[int, int, int], bot: tuple[int, int, int], horizon: int) -> None:
        for y in range(horizon):
            t = y / max(1, horizon - 1)
            c = tuple(int(top[k] * (1 - t) + bot[k] * t) for k in range(3))
            d.line([(0, y), (s, y)], fill=c)

    jx = rng.randint(-14, 14)
    jy = rng.randint(-8, 8)
    tone = rng.randint(-6, 6)
    if scene_kind == "dog_in_snow":
        sky_gradient((175, 205, 238), (228, 238, 248), 190)
        d.rectangle([0, 185, s, s], fill=(246, 250, 255))
        d.ellipse([-40, 165, 240, 245], fill=(236, 243, 252))
        # Pine trees
        for tx in (55, 320):
            d.polygon([(tx, 95), (tx - 32, 190), (tx + 32, 190)], fill=(38, 86, 56))
        # Brown dog silhouette in snow
        bx = 160 + jx
        d.ellipse([bx, 235, bx + 95, 285], fill=(118, 72, 38))  # body
        d.ellipse([bx + 75, 208, bx + 120, 252], fill=(126, 78, 42))  # head
        d.polygon([(bx + 85, 212), (bx + 96, 192), (bx + 105, 215)], fill=(92, 54, 28))  # ear
        d.ellipse([bx + 114, 224, bx + 126, 234], fill=(25, 22, 20))  # nose
        for lx in (bx + 12, bx + 30, bx + 68, bx + 84):
            d.rectangle([lx, 275, lx + 10, 322], fill=(108, 64, 34))
        d.line([(bx, 245), (bx - 24, 220)], fill=(118, 72, 38), width=8)
        for _ in range(45):
            fx, fy = rng.randint(8, s - 8), rng.randint(8, 240)
            d.ellipse([fx, fy, fx + 4, fy + 4], fill=(255, 255, 255))

    elif scene_kind == "beach_sunset":
        sky_gradient((88, 38, 110), (255, 128, 42), 210)
        d.ellipse([152 + jx, 128, 232 + jx, 208], fill=(255, 224, 98))  # setting sun
        d.rectangle([0, 205, s, 290], fill=(24, 112, 148))  # ocean
        for wy in range(212, 285, 12):
            d.line([(135 + jx, wy), (248 + jx, wy)], fill=(255, 186, 82), width=3)
        d.polygon([(0, 282), (s, 268), (s, s), (0, s)], fill=(232, 202, 146))  # sand
        # Palm silhouette
        d.line([(68, 355), (92, 165)], fill=(28, 22, 26), width=11)
        for ang in (-55, -25, 10, 45, 75):
            rad = math.radians(ang)
            d.line(
                [(92, 165), (int(92 + 65 * math.cos(rad)), int(165 + 38 * math.sin(rad)))],
                fill=(26, 36, 28),
                width=6,
            )

    elif scene_kind == "birthday_cake_garden":
        sky_gradient((130, 198, 245), (195, 230, 250), 150)
        d.rectangle([0, 150, s, s], fill=(66, 148, 64))  # green garden lawn
        d.ellipse([70, 250, 314, 345], fill=(220, 225, 230))  # table plate
        d.rectangle([115 + jx, 198, 269 + jx, 286], fill=(248, 232, 212))  # cake base
        d.rectangle([115 + jx, 192, 269 + jx, 218], fill=(255, 145, 178))  # pink frosting
        for cx in range(138 + jx, 255 + jx, 26):
            d.rectangle([cx, 160, cx + 7, 192], fill=(90, 175, 250))
            d.ellipse([cx - 2, 144, cx + 9, 160], fill=(255, 215, 45))  # candle flame

    elif scene_kind == "snowy_mountains":
        sky_gradient((42, 102, 188), (158, 206, 248), 235)
        d.polygon([(10, 260), (135 + jx, 92), (265, 260)], fill=(96, 108, 126))
        d.polygon([(135 + jx, 92), (100 + jx, 140), (170 + jx, 140)], fill=(250, 252, 255))
        d.polygon([(140, 265), (275, 78), (380, 265)], fill=(78, 92, 112))
        d.polygon([(275, 78), (236, 136), (314, 136)], fill=(252, 254, 255))
        d.rectangle([0, 260, s, s], fill=(54, 124, 72))

    elif scene_kind == "red_car_street":
        sky_gradient((145, 188, 230), (212, 226, 238), 185)
        d.rectangle([0, 185, s, 265], fill=(188, 176, 160))  # buildings backdrop
        d.rectangle([0, 265, s, s], fill=(74, 78, 84))  # asphalt street
        cx = 82 + jx
        d.rectangle([cx, 235, cx + 220, 285], fill=(208, 32, 38))  # red car body
        d.polygon(
            [(cx + 45, 235), (cx + 78, 196), (cx + 158, 196), (cx + 188, 235)],
            fill=(196, 28, 34),
        )
        d.polygon(
            [(cx + 82, 202), (cx + 152, 202), (cx + 175, 232), (cx + 56, 232)],
            fill=(178, 222, 242),
        )
        for wx in (cx + 36, cx + 160):
            d.ellipse([wx, 266, wx + 44, wx + 310 - 266 + 266], fill=(26, 28, 30))

    elif scene_kind == "sailboat_ocean":
        sky_gradient((68, 152, 232), (186, 226, 252), 215)
        d.rectangle([0, 215, s, s], fill=(18, 92, 164))
        bx = 135 + jx
        d.polygon([(bx, 245), (bx + 115, 245), (bx + 92, 272), (bx + 22, 272)], fill=(132, 68, 36))
        d.line([(bx + 58, 102), (bx + 58, 245)], fill=(235, 235, 235), width=4)
        d.polygon([(bx + 61, 108), (bx + 61, 236), (bx + 118, 236)], fill=(252, 252, 254))
        d.polygon([(bx + 54, 122), (bx + 54, 236), (bx + 10, 236)], fill=(244, 246, 250))

    elif scene_kind == "campfire_night":
        sky_gradient((10, 14, 34), (24, 32, 58), 255)
        for _ in range(50):
            sx, sy = rng.randint(6, s - 6), rng.randint(6, 210)
            d.ellipse([sx, sy, sx + 2, sy + 2], fill=(245, 248, 255))
        d.rectangle([0, 255, s, s], fill=(22, 34, 24))
        fx = 192 + jx
        d.line([(fx - 52, 312), (fx + 48, 286)], fill=(96, 58, 30), width=14)
        d.line([(fx - 46, 286), (fx + 52, 312)], fill=(84, 50, 26), width=14)
        d.polygon([(fx - 36, 292), (fx, 184), (fx + 36, 292)], fill=(252, 108, 24))
        d.polygon([(fx - 20, 292), (fx, 214), (fx + 20, 292)], fill=(255, 216, 54))

    elif scene_kind == "orange_cat_sofa":
        d.rectangle([0, 0, s, 210], fill=(232, 224, 210))
        d.rectangle([0, 175, s, s], fill=(48, 68, 96))  # dark blue sofa
        cx = 135 + jx
        d.ellipse([cx, 218, cx + 118, 284], fill=(226, 134, 42))  # curled orange cat
        d.ellipse([cx + 76, 192, cx + 132, 246], fill=(232, 142, 48))  # head
        d.polygon([(cx + 82, 198), (cx + 92, 174), (cx + 102, 198)], fill=(214, 118, 34))
        d.polygon([(cx + 108, 198), (cx + 120, 174), (cx + 128, 198)], fill=(214, 118, 34))

    elif scene_kind == "hot_air_balloon":
        sky_gradient((58, 138, 228), (178, 222, 252), 310)
        d.rectangle([0, 310, s, s], fill=(78, 148, 72))
        bx = 142 + jx
        d.ellipse([bx, 72, bx + 104, 192], fill=(236, 62, 54))
        d.ellipse([bx + 22, 72, bx + 82, 192], fill=(252, 198, 42))
        d.rectangle([bx + 40, 214, bx + 64, 238], fill=(122, 78, 42))
        d.line([(bx + 36, 188), (bx + 42, 214)], fill=(80, 80, 80), width=2)
        d.line([(bx + 68, 188), (bx + 62, 214)], fill=(80, 80, 80), width=2)

    elif scene_kind == "pizza_table":
        # Red-white checkered tablecloth
        for ry in range(0, s, 32):
            for rx in range(0, s, 32):
                c = (212 + tone, 48, 48) if ((rx // 32 + ry // 32) % 2 == 0) else (248, 246, 242)
                d.rectangle([rx, ry, rx + 32, ry + 32], fill=c)
        d.ellipse([54 + jx, 54 + jy, 330 + jx, 330 + jy], fill=(245, 245, 245))  # white plate
        d.ellipse([76 + jx, 76 + jy, 308 + jx, 308 + jy], fill=(218, 162, 78))  # crust
        d.ellipse([92 + jx, 92 + jy, 292 + jx, 292 + jy], fill=(244, 206, 88))  # melted cheese
        for px, py in ((135, 135), (215, 130), (175, 185), (130, 225), (225, 220), (185, 250)):
            d.ellipse([px + jx, py + jy, px + jx + 28, py + jy + 28], fill=(186, 34, 32))  # pepperoni

    elif scene_kind == "yellow_bicycle":
        d.rectangle([0, 0, s, 285], fill=(158, 78, 62))  # brick wall
        for by in range(0, 285, 24):
            d.line([(0, by), (s, by)], fill=(198, 186, 174), width=2)
        d.rectangle([0, 285, s, s], fill=(98, 100, 104))
        bx = 78 + jx
        d.ellipse([bx, 224, bx + 84, 308], outline=(30, 30, 32), width=8)
        d.ellipse([bx + 142, 224, bx + 226, 308], outline=(30, 30, 32), width=8)
        d.line([(bx + 42, 266), (bx + 105, 206), (bx + 184, 266), (bx + 115, 266), (bx + 42, 266)], fill=(248, 206, 32), width=7)
        d.line([(bx + 165, 185), (bx + 184, 266)], fill=(248, 206, 32), width=7)

    else:
        # Generic varied distractor photo (geometric indoor/outdoor color blocks & shapes)
        base_a = (rng.randint(40, 220), rng.randint(40, 220), rng.randint(40, 220))
        base_b = (rng.randint(40, 220), rng.randint(40, 220), rng.randint(40, 220))
        sky_gradient(base_a, base_b, rng.randint(140, 260))
        for _ in range(rng.randint(4, 9)):
            x0, y0 = rng.randint(0, s - 60), rng.randint(0, s - 60)
            x1, y1 = x0 + rng.randint(30, 120), y0 + rng.randint(30, 120)
            col = (rng.randint(25, 235), rng.randint(25, 235), rng.randint(25, 235))
            if rng.random() < 0.5:
                d.rectangle([x0, y0, x1, y1], fill=col)
            else:
                d.ellipse([x0, y0, x1, y1], fill=col)

    # Deterministic 1-pixel corner watermark of seed bits guarantees unique JPEG bytes across bursts
    d.point((s - 1, s - 1), fill=((seed * 37) % 255, (seed * 73) % 255, (seed * 131) % 255))
    return _save_jpeg_with_exif(img, dt_original, gps_lat_lon, quality=84)


def apply_mtime_and_provenance(
    path: Path,
    mtime_epoch: float,
    where_from_url: str | None = None,
) -> None:
    """Applies deterministic `mtime` (including lying bulk-copy dates) and OS download provenance."""
    os.utime(path, (mtime_epoch, mtime_epoch))
    if not where_from_url:
        return

    if sys.platform == "darwin":
        plist_xml = (
            '<?xml version="1.0" encoding="UTF-8"?>'
            '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" '
            '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">'
            f"<plist version=\"1.0\"><array><string>{xml_escape(where_from_url)}</string></array></plist>"
        ).encode("utf-8")
        _macos_setxattr(path, b"com.apple.metadata:kMDItemWhereFroms", plist_xml)
        # Setting xattr updates ctime; re-assert mtime just in case
        os.utime(path, (mtime_epoch, mtime_epoch))
    elif os.name == "nt":
        try:
            ads_path = f"{path}:Zone.Identifier"
            with open(ads_path, "w", encoding="utf-8") as f:
                f.write(f"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={where_from_url}\r\n")
            os.utime(path, (mtime_epoch, mtime_epoch))
        except OSError:
            pass


_LIBC = None


def _macos_setxattr(path: Path, attr_name: bytes, value: bytes) -> None:
    global _LIBC
    if _LIBC is None:
        lib_path = ctypes.util.find_library("c")
        if not lib_path:
            return
        _LIBC = ctypes.CDLL(lib_path)
        _LIBC.setxattr.argtypes = [
            ctypes.c_char_p,
            ctypes.c_char_p,
            ctypes.c_void_p,
            ctypes.c_size_t,
            ctypes.c_uint32,
            ctypes.c_int,
        ]
        _LIBC.setxattr.restype = ctypes.c_int
    XATTR_NOFOLLOW = 0x0001
    _LIBC.setxattr(os.fsencode(path), attr_name, value, len(value), 0, XATTR_NOFOLLOW)
