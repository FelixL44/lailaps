#!/usr/bin/env python3
"""Small phone-gallery benchmark (FEL-237): photos next to chat screenshots that mention the same words.

The big public corpus has no chats and no one-word queries, so it could not see that weighting text
matches higher pushes screenshots above photos. Two query groups pull in opposite directions:
  - photos_visual: short scene queries ("Hund im Schnee"); chats that merely mention the words are traps.
  - scans_and_doc_photos: one or two words that stand in exactly one screenshot ("Mietvertrag").
All queries are `dev`.
"""

from __future__ import annotations

import argparse
import json
import random
import shutil
from pathlib import Path

import blake3
from PIL import Image, ImageDraw

from format_writers import _load_font, _save_jpeg_with_exif, render_visual_scene_jpeg

SEED = 20261222
CHATS = 260
PER_SCENE = 6
OTHER_PHOTOS = 120

# scene_kind -> (language, query) pairs
SCENE_QUERIES = {
    "dog_in_snow": [("de", "Hund im Schnee"), ("en", "dog in the snow")],
    "beach_sunset": [("de", "Sonnenuntergang am Strand"), ("de", "Palme am Meer")],
    "birthday_cake_garden": [("de", "Kuchen im Garten"), ("de", "Torte mit Kerzen")],
    "snowy_mountains": [("de", "Berge mit Schnee"), ("es", "montañas con nieve")],
    "red_car_street": [("de", "rotes Auto"), ("de", "Auto auf der Straße")],
    "sailboat_ocean": [("de", "Boot auf dem Meer"), ("de", "Segelboot")],
    "campfire_night": [("de", "Feuer in der Nacht"), ("en", "campfire at night")],
    "orange_cat_sofa": [("de", "Katze auf dem Sofa"), ("de", "schlafende Katze")],
    "hot_air_balloon": [("de", "Ballon am Himmel"), ("pt", "balão no céu")],
    "pizza_table": [("de", "Pizza"), ("de", "Pizza auf dem Tisch")],
    "yellow_bicycle": [("de", "gelbes Fahrrad"), ("de", "Fahrrad vor einer Mauer")],
}

# (language, query, screenshot lines); the words of the query stand in no other file.
KEYWORD_TARGETS = [
    ("de", "Mietvertrag", ["Hausverwaltung Nord", "anbei der Mietvertrag für die Wohnung", "bitte bis Freitag unterschreiben", "und zurück an unser Büro"]),
    ("de", "Stromrechnung", ["Stadtwerke Kundenservice", "Ihre Stromrechnung liegt bereit", "Betrag 84,20 Euro wird am 3. abgebucht", "Vielen Dank"]),
    ("de", "Impftermin", ["Praxis am Markt", "Ihr Impftermin ist am 14. März um 9 Uhr", "bitte bringen Sie den Ausweis mit", "bis dann"]),
    ("de", "Kaution", ["Hallo, wegen der Übergabe", "die Kaution überweise ich morgen", "zwei Monatsmieten wie besprochen", "liebe Grüße Jana"]),
    ("de", "Zugverbindung", ["Reiseplan", "Zugverbindung nach Hamburg ab Gleis 7", "Abfahrt 10:42 Ankunft 13:05", "Wagen 23 Platz 61"]),
    ("de", "Lasagne", ["Oma schreibt", "für die Lasagne brauchst du Hackfleisch", "Tomaten, Milch und viel Käse", "45 Minuten in den Ofen"]),
    ("de", "Zeugnisnoten", ["Klassenchat 10b", "die Zeugnisnoten stehen ab Montag online", "bitte selbst nachschauen", "Frau Weber"]),
    ("de", "Fundbüro", ["Info Verkehrsbetriebe", "Ihre Tasche liegt im Fundbüro", "Montag bis Freitag 8 bis 16 Uhr", "Nummer 5521"]),
    ("en", "boarding", ["Airline update", "boarding starts at gate B12", "please have your documents ready", "departure 18:20"]),
    ("de", "Kündigungsfrist", ["Studio Fit", "die Kündigungsfrist beträgt drei Monate", "zum Ende des Quartals", "Ihr Team"]),
    ("de", "Adresse Zahnarzt", ["Mama schreibt", "die Adresse vom Zahnarzt ist Lindenweg 12", "zweiter Stock links klingeln", "bis später"]),
    ("de", "Rezept Pfannkuchen", ["Tante Eva", "Rezept für Pfannkuchen: 3 Eier und Mehl", "dazu Milch und eine Prise Salz", "guten Appetit"]),
    ("de", "Gutschein Kino", ["Alles Gute von uns", "der Gutschein fürs Kino gilt zwei Jahre", "einfach an der Kasse zeigen", "viel Spaß dabei"]),
    ("es", "reserva hotel", ["Recepción", "su reserva en el hotel está confirmada", "tres noches con desayuno incluido", "gracias"]),
]

# Everyday lines that mention the scene words without being about a picture.
TRAPS = [
    "Der Hund war heute schon draußen", "Gehst du nachher noch mit dem Hund?", "Hier liegt so viel Schnee, Bus fällt aus",
    "Bei dem Schnee fahre ich nicht", "Wir treffen uns am Strand gegen vier", "War schön am Strand gestern",
    "Ich vermisse das Meer", "Fahrt ihr wieder ans Meer?", "Bringst du den Kuchen mit?", "Der Kuchen ist schon weg",
    "Bin noch im Garten, komme gleich", "Kannst du im Garten gießen?", "In die Berge fahren wir erst im März",
    "Das Auto steht in der Werkstatt", "Hast du das Auto heute?", "Die Straße ist gesperrt", "Papa hat ein Boot gemietet",
    "Das Boot fährt erst um zehn", "Letzte Nacht kaum geschlafen", "Gute Nacht, bis morgen", "Die Katze hat wieder nichts gefressen",
    "Wer füttert die Katze am Wochenende?", "Liege nur auf dem Sofa", "Das Sofa kommt am Dienstag", "Sollen wir Pizza bestellen?",
    "Pizza oder Nudeln?", "Reservierst du einen Tisch?", "Mein Fahrrad hat einen Platten", "Nehme das Fahrrad, bin in zehn Minuten da",
    "Der Himmel sieht nach Regen aus", "Kerzen habe ich noch zu Hause", "Feuer frei, bin bereit", "Der Luftballon ist geplatzt",
]
SMALLTALK = [
    "Guten Morgen", "Bin gleich da", "Ja passt für mich", "Wann kommst du heute?", "Ich melde mich später", "Alles klar, danke dir",
    "Haha ja genau", "Kein Problem", "Wie war dein Tag?", "Bin noch auf der Arbeit", "Ruf mich kurz an", "Das weiß ich leider nicht",
    "Schaffst du das bis sechs?", "Ich frag mal die anderen", "Okay dann bis morgen", "Hab dich lieb", "Muss noch einkaufen",
    "Sorry gerade erst gesehen", "Klingt gut", "Was machst du am Wochenende?", "Ich bin müde", "Hast du kurz Zeit?",
]
NAMES = ["Lena", "Jonas", "Mama", "Papa", "Tim", "Sara", "WG Gruppe", "Oma", "Marie", "Fußball", "Paul", "Nina"]


# Pillow's bundled font has no umlauts; the index treats both spellings alike (`ue` = `ü`).
ASCII = str.maketrans({"ä": "ae", "ö": "oe", "ü": "ue", "Ä": "Ae", "Ö": "Oe", "Ü": "Ue", "ß": "ss", "á": "a", "é": "e", "ó": "o", "ñ": "n"})


def render_chat(title: str, lines: list[str], seed: int) -> bytes:
    """A phone chat: status bar, header, alternating bubbles with times."""
    title, lines = title.translate(ASCII), [line.translate(ASCII) for line in lines]
    rng = random.Random(seed)
    w, h = 780, 1380
    dark = rng.random() < 0.3
    bg, ink = ((18, 24, 28), (235, 238, 240)) if dark else ((236, 229, 221), (17, 27, 33))
    mine, other = ((0, 92, 75), (32, 44, 51)) if dark else ((217, 253, 211), (255, 255, 255))
    img = Image.new("RGB", (w, h), bg)
    d = ImageDraw.Draw(img)
    f, small = _load_font(30), _load_font(21)
    hour, minute = rng.randint(7, 22), rng.randint(0, 59)
    d.rectangle([0, 0, w, 130], fill=other)
    d.text((40, 14), f"{hour:02d}:{minute:02d}", fill=ink, font=small)
    d.text((620, 14), "LTE 81%", fill=ink, font=small)
    d.text((90, 66), title, fill=ink, font=f)
    y = 170
    for i, line in enumerate(lines):
        right = rng.random() < 0.5
        tw = int(d.textlength(line, font=f))
        x = w - tw - 80 if right else 40
        d.rounded_rectangle([x - 18, y, x + tw + 22, y + 84], 18, fill=mine if right else other)
        d.text((x, y + 8), line, fill=ink, font=f)
        minute += rng.randint(0, 6)
        d.text((x + tw - 50, y + 52), f"{(hour + minute // 60) % 24:02d}:{minute % 60:02d}", fill=(130, 140, 145), font=small)
        y += 108
    d.point((w - 1, h - 1), fill=(seed * 37 % 255, seed * 73 % 255, seed * 131 % 255))
    return _save_jpeg_with_exif(img, None, None, quality=86)


def build(out_dir: Path) -> int:
    corpus = out_dir / "corpus"
    if corpus.exists():
        shutil.rmtree(corpus)
    corpus.mkdir(parents=True)
    # A keyword target must be the only file with its words, else its qrels are wrong.
    noise = " ".join([*TRAPS, *SMALLTALK, *NAMES]).lower()
    for i, (_, text, _) in enumerate(KEYWORD_TARGETS):
        others = " ".join(line for j, t in enumerate(KEYWORD_TARGETS) if j != i for line in t[2]).lower()
        for word in text.lower().split():
            assert word not in noise and word not in others, f"keyword {word!r} is not unique"
    rng = random.Random(SEED)
    n_files = 0

    def write(data: bytes) -> str:
        nonlocal n_files
        # Opaque, shuffled-looking names like a phone gallery: no channel may win by file name.
        name = f"{blake3.blake3(data).hexdigest()[:24].upper()}.jpg"
        (corpus / name).write_bytes(data)
        n_files += 1
        return blake3.blake3(data).hexdigest()

    queries = []

    def query(prefix: str, slice_: str, lang: str, text: str, hashes: list[str]) -> None:
        n = sum(q["query_id"].startswith(prefix) for q in queries) + 1
        queries.append(
            {
                "query_id": f"{prefix}{n:02d}",
                "split": "dev",
                "query": text,
                "query_lang": lang,
                "primary_slice": slice_,
                "slices": [],
                "source": "synthetic_public",
                "qrels": [{"content_blake3": h, "grade": 2} for h in hashes],
            }
        )

    for s, (scene, qs) in enumerate(SCENE_QUERIES.items()):
        hashes = [write(render_visual_scene_jpeg(scene, seed=SEED + s * 100 + i)) for i in range(PER_SCENE)]
        for lang, text in qs:
            query("shot_pv_", "photos_visual", lang, text, hashes)
    for i, (lang, text, lines) in enumerate(KEYWORD_TARGETS):
        query("shot_kw_", "scans_and_doc_photos", lang, text, [write(render_chat(lines[0], lines[1:], SEED + 5000 + i))])
    for i in range(OTHER_PHOTOS):
        write(render_visual_scene_jpeg("distractor", seed=SEED + 10_000 + i))
    for i in range(CHATS):
        lines = rng.sample(TRAPS, rng.choice([0, 1, 1, 2])) + rng.sample(SMALLTALK, rng.randint(5, 8))
        rng.shuffle(lines)
        write(render_chat(rng.choice(NAMES), lines, SEED + 20_000 + i))

    with open(out_dir / "queries.jsonl", "w", encoding="utf-8") as f:
        for q in queries:
            f.write(json.dumps(q, ensure_ascii=False) + "\n")
    print(f"==> {n_files} files, {len(queries)} dev queries -> {out_dir}")
    return n_files


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out-dir", type=Path, default=Path(__file__).resolve().parent / "public" / "screenshots")
    build(ap.parse_args().out_dir)
