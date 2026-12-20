"""120 stratified, leak-free public evaluation scenarios across the 6 mandatory slices.

Split per slice: first 5 -> `dev` (30 total), remaining 15 -> `test` (90 total).
"""

from __future__ import annotations

from dataclasses import dataclass, field

# Bulk copy timestamp ("lying mtime": 2026-11-28 14:22:00 UTC) simulating a migrated folder.
LYING_COPY_MTIME = 1795875720.0


@dataclass
class DocBlueprint:
    doc_id: str
    rel_path: str
    kind: str  # digital_pdf | scan_pdf | docx | xlsx | pptx | text | doc_photo | visual_photo
    lines: list[str] = field(default_factory=list)
    table_rows: list[list[str]] = field(default_factory=list)
    scene_kind: str = "distractor"
    mtime_epoch: float = LYING_COPY_MTIME
    pdf_creation_compact: str = "20240815103000"
    exif_dt: str | None = None
    exif_gps: tuple[float, float] | None = None
    where_from_url: str | None = None


@dataclass
class ScenarioSpec:
    query_id: str
    split: str  # dev | test
    primary_slice: str
    extra_slices: list[str]
    query_lang: str
    query: str
    primary_doc: DocBlueprint  # grade = 2
    secondary_docs: list[DocBlueprint] = field(default_factory=list)  # grade = 1


def build_all_120_scenarios() -> list[ScenarioSpec]:
    scenarios: list[ScenarioSpec] = []
    scenarios.extend(_build_cross_lingual())
    scenarios.extend(_build_opaque_name())
    scenarios.extend(_build_scans_and_doc_photos())
    scenarios.extend(_build_photos_visual())
    scenarios.extend(_build_temporal_and_geo())
    scenarios.extend(_build_exact_nav())
    assert len(scenarios) == 120, f"Expected 120 scenarios, got {len(scenarios)}"
    return scenarios


def _split_for(idx_zero_based: int) -> str:
    return "dev" if idx_zero_based < 5 else "test"


def _build_cross_lingual() -> list[ScenarioSpec]:
    raw = [
        (
            "de",
            "Studienbescheinigung von der Universität in Mexiko",
            "Documents/Uni_Ausland/constancia_udg_2024.pdf",
            "digital_pdf",
            [
                "UNIVERSIDAD DE GUADALAJARA - CENTRO UNIVERSITARIO DE CIENCIAS EXACTAS",
                "Fecha de emision: 19 de agosto de 2024",
                "CONSTANCIA OFICIAL DE INSCRIPCION ACADEMICA",
                "Se hace constar que el estudiante de intercambio se encuentra matriculado",
                "en el programa de Ingenieria en Computacion durante el calendario 2024-B",
                "con carga completa de creditos ordinarios en Guadalajara, Jalisco.",
            ],
            "https://siiiau.udg.mx/escolar/constancias/descarga.pdf",
            (
                "Documents/Uni_Ausland/borrador_solicitud_2023.pdf",
                [
                    "UNIVERSIDAD DE GUADALAJARA - SOLICITUD PRELIMINAR DE ADMISION 2023",
                    "Formulario previo de postulacion para movilidad estudiantil internacional.",
                ],
            ),
        ),
        (
            "de",
            "Mietvertrag für unsere WG-Wohnung in Lissabon",
            "Documents/Vertraege_Wohnen/arrendamento_alfama.docx",
            "docx",
            [
                "CONTRATO DE ARRENDAMENTO HABITACIONAL A PRAZO CERTO",
                "Celebrado em Lisboa, aos 01 de setembro de 2023",
                "Imovel: Apartamento T3 sito na Rua dos Remedios, freguesia de Santa Maria Maior.",
                "Renda mensal convencionada: setecentos e oitenta euros pagos por transferencia.",
                "Caucao equivalente a dois meses de renda entregue na assinatura.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Notaufnahme Rechnung wegen Lebensmittelvergiftung im Spanienurlaub",
            "Documents/Gesundheit/clinica_valencia_urgencias.pdf",
            "digital_pdf",
            [
                "HOSPITAL CLINICO DE VALENCIA - SERVICIO DE URGENCIAS MEDICAS",
                "Fecha de ingreso: 14 de julio de 2023",
                "FACTURA DETALLADA DE ATENCION HOSPITALARIA",
                "Diagnostico principal: Gastroenteritis aguda de origen bacteriano alimentario.",
                "Tratamiento administrado: Rehidratacion intravenosa con suero salino y antiemeticos.",
                "Importe total abonado con tarjeta: 245,00 EUR.",
            ],
            None,
            None,
        ),
        (
            "en",
            "severance agreement and garden leave terms from Munich internship",
            "Documents/Arbeit_Bewerbung/aufhebungsvertrag_maerz2024.pdf",
            "digital_pdf",
            [
                "AUFHEBUNGSVERTRAG UND FREISTELLUNGSVEREINBARUNG",
                "München, den 15. März 2024",
                "Das bestehende Werkstudentenverhältnis endet einvernehmlich zum 30. April 2024.",
                "Der Mitarbeiter wird ab sofort unter Fortzahlung der Vergütung unwiderruflich freigestellt.",
                "Als Ausgleich für den Verlust des Arbeitsplatzes wird eine Abfindung von 1.800 EUR gezahlt.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Kautionsrückzahlung und Übergabeprotokoll vom Auszug in Porto",
            "Documents/Vertraege_Wohnen/auto_vistoria_chaves_2024.pdf",
            "digital_pdf",
            [
                "AUTO DE VISTORIA DE ENTREGA DE CHAVES E DEVOLUCAO DE CAUCAO",
                "Porto, 31 de janeiro de 2024",
                "O senhorio declara ter recebido as chaves do imovel sem danos estruturais.",
                "O deposito de garantia no valor de 1.100 EUR sera reembolsado integralmente em 5 dias.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Zahnarztrechnung für die Wurzelbehandlung im Auslandsjahr",
            "Documents/Gesundheit/odontologia_endodoncia_2023.pdf",
            "digital_pdf",
            [
                "CLINICA DENTAL CHAPULTEPEC - RECIBO DE HONORARIOS MEDICOS",
                "11 de noviembre de 2023",
                "Procedimiento realizado: Tratamiento de conducto radicular en molar inferior derecho",
                "incluyendo radiografia periapical, anestesia local y reconstruccion con resina.",
                "Total pagado: 3,450.00 MXN.",
            ],
            None,
            None,
        ),
        (
            "en",
            "landlord confirmation letter required for city hall address registration",
            "Documents/Vertraege_Wohnen/wohnungsgeberbestaetigung_berlin.pdf",
            "digital_pdf",
            [
                "WOHNUNGSGEBERBESTAETIGUNG GEMAESS PARAGRAPH 19 BUNDESMELDEGESETZ",
                "Ausgestellt am 02. Oktober 2024 in Berlin-Kreuzberg",
                "Hiermit wird der Einzug des Mieters in die Wohnung im 3. Obergeschoss links bestätigt",
                "zur Vorlage beim Bürgeramt zwecks amtlicher Anmeldung des Wohnsitzes.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Gepäckverlust Entschädigungsschreiben der brasilianischen Fluggesellschaft",
            "Documents/Reisen/indemnizacao_bagagem_extraviada.pdf",
            "digital_pdf",
            [
                "LINHAS AEREAS DO ATLANTICO SUL - TERMO DE LIQUIDACAO DE SINISTRO",
                "Sao Paulo, 22 de fevereiro de 2024",
                "Referente a reclamacao de extravio definitivo de mala despachada no voo LA-8094.",
                "Autorizamos o pagamento compensatorio de 4.200 BRL mediante transferencia bancaria.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Stromabrechnung mit Nachzahlung für die Wohnung in Madrid",
            "Documents/Steuern_Finanzen/liquidacion_electricidad_anual.pdf",
            "digital_pdf",
            [
                "IBERENERGIA COMERCIALIZADORA - REGULARIZACION ANUAL DE SUMINISTRO ELECTRICO",
                "Madrid, 18 de enero de 2024",
                "Lectura real acumulada superior al consumo estimado en calle Atocha 44.",
                "Saldo pendiente a pagar por el titular mediante domiciliacion: 138,40 EUR.",
            ],
            None,
            None,
        ),
        (
            "en",
            "customs duty assessment notice for imported mechanical keyboard",
            "Documents/Steuern_Finanzen/einfuhrabgabenbescheid_zollamt.pdf",
            "digital_pdf",
            [
                "HAUPTZOLLAMT FRANKFURT AM MAIN - EINFUHRABGABENBESCHEID",
                "Datum: 09. Mai 2024",
                "Warenbeschreibung: Elektronische Computertastatur mit Aluminiumgehäuse aus Südkorea.",
                "Festgesetzte Einfuhrumsatzsteuer neunundzwanzig Euro und achtzig Cent.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Laborwerte und großes Blutbild aus der Klinik in Lissabon",
            "Documents/Gesundheit/analises_clinicas_hemograma.pdf",
            "digital_pdf",
            [
                "LABORATORIO CENTRAL DE PATOLOGIA CLINICA - LISBOA",
                "Data da colheita: 06 de marco de 2024",
                "Hemograma completo, ferritina serica, colesterol LDL, glicemia em jejum e tiróide TSH.",
                "Todos os parametros hematologicos encontram-se dentro dos intervalos de referencia.",
            ],
            None,
            None,
        ),
        (
            "es",
            "presupuesto de reparacion de la caja de cambios del coche en Alemania",
            "Documents/Auto_Mobilitaet/kostenvoranschlag_getriebe_kfz.pdf",
            "digital_pdf",
            [
                "MEISTERWERKSTATT AUTOTECHNIK NORD - KOSTENVORANSCHLAG",
                "Hamburg, 27. Juni 2024",
                "Instandsetzung Schaltgetriebe, Austausch Kupplungssatz und Zweimassenschwungrad",
                "inklusive Getriebeölwechsel und acht Arbeitsstunden: Gesamtbetrag 1.640,00 EUR.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Stipendienzusage und monatliche Förderrate für das Forschungsprojekt",
            "Documents/Uni_Ausland/fellowship_award_letter_2024.pdf",
            "digital_pdf",
            [
                "EUROPEAN RESEARCH MOBILITY FOUNDATION - GRANT AWARD NOTIFICATION",
                "Brussels, 12 April 2024",
                "We are pleased to confirm your selection for the visiting research fellowship.",
                "You will receive a monthly living stipend of 1,450 EUR plus a travel allowance.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Polizeibericht über den gestohlenen Rucksack in Barcelona",
            "Documents/Reisen/denuncia_comisaria_mossosd.pdf",
            "digital_pdf",
            [
                "COMISARIA DEL DISTRITO DE CIUTAT VELLA - ACTA DE DENUNCIA",
                "Barcelona, 08 de agosto de 2023",
                "El denunciante manifiesta la sustraccion al descuido de una mochila negra",
                "que contenia camara fotografica, auriculares y documentacion personal en la estacion.",
            ],
            None,
            None,
        ),
        (
            "pt",
            "regulamento de protecao de dados e trabalho remoto da empresa alema",
            "Documents/Arbeit_Bewerbung/betriebsvereinbarung_mobiles_arbeiten.docx",
            "docx",
            [
                "BETRIEBSVEREINBARUNG ZUM MOBILEN ARBEITEN UND DATENSCHUTZ IM HOMEOFFICE",
                "Gültig ab 01. Januar 2024",
                "Dienstliche Endgeräte müssen mit Festplattenverschlüsselung und Sichtschutzfolie betrieben werden.",
                "Vertrauliche Kundendaten dürfen im öffentlichen Raum nicht ungeschützt eingesehen werden.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Notenübersicht der bestandenen Kurse aus dem Austauschsemester",
            "Documents/Uni_Ausland/kardex_calificaciones_final.pdf",
            "digital_pdf",
            [
                "CERTIFICADO PARCIAL DE CALIFICACIONES - HISTORIAL ACADEMICO",
                "Guadalajara, 19 de diciembre de 2023",
                "Sistemas Distribuidos: 96/100 (Aprobado) | Recuperacion de Informacion: 98/100 (Aprobado)",
                "Procesamiento de Lenguaje Natural: 95/100 (Aprobado) | Promedio general: 96.3.",
            ],
            None,
            None,
        ),
        (
            "en",
            "bicycle insurance theft reimbursement approval notice",
            "Documents/Steuern_Finanzen/schadenregulierung_fahrraddiebstahl.pdf",
            "digital_pdf",
            [
                "ALPENLAND SACHVERSICHERUNG AG - REGULIERUNGSZUSAGE HAUSRAT",
                "München, 19. Juli 2024",
                "Nach Prüfung der polizeilichen Anzeige erstatten wir für das entwendete Trekkingrad",
                "den Neuwert abzüglich Selbstbeteiligung in Höhe von 920,00 Euro auf Ihr Girokonto.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Hausordnung zur Mülltrennung und Nachtruhe in der Wohnanlage",
            "Documents/Vertraege_Wohnen/reglamento_comunidad_vecinos.docx",
            "docx",
            [
                "NORMAS DE CONVIVENCIA INTERNA DE LA COMUNIDAD DE PROPIETARIOS",
                "Aprobado en junta ordinaria el 04 de mayo de 2023",
                "Queda prohibido producir ruidos molestos entre las veintidos horas y las ocho de la manana.",
                "Los residuos organicos y envases reciclables deben depositarse en contenedores separados.",
            ],
            None,
            None,
        ),
        (
            "de",
            "Kündigungsschreiben für das Fitnessstudio in Lissabon",
            "Documents/Vertraege_Wohnen/cancelamento_ginasio_mensal.pdf",
            "digital_pdf",
            [
                "CONFIRMACAO DE RESCISAO DE CONTRATO DE ADESAO DESPORTIVA",
                "Lisboa, 15 de janeiro de 2024",
                "Confirmamos o encerramento definitivo da sua inscricao mensal no ginasio",
                "com efeitos a partir do final do corrente mes sem cobrancas adicionais.",
            ],
            None,
            None,
        ),
        (
            "en",
            "Ingredients and resting time for traditional sourdough rye bread recipe",
            "Documents/Notizen_Privat/sauerteig_roggenbrot_anleitung.md",
            "text",
            [
                "# Klassisches Roggenmischbrot mit dreistufigem Natursauerteig",
                "Erstellt am 03. November 2024",
                "- 450 g Roggenvollkornmehl Typ 1150, 200 g Weizenmehl Typ 1050, 14 g Meersalz",
                "- Stockgare 3 Stunden bei Raumtemperatur, danach 14 Stunden kalte Stückgare im Gärkörbchen",
                "- Im vorgeheizten Gusseisentopf bei 250 Grad mit Schwaden anbacken.",
            ],
            None,
            None,
        ),
    ]

    out: list[ScenarioSpec] = []
    for idx, (qlang, qtext, rpath, kind, lines, url, sec) in enumerate(raw):
        qid = f"pub_xl_{idx + 1:02d}"
        pdoc = DocBlueprint(
            doc_id=f"{qid}_primary",
            rel_path=rpath,
            kind=kind,
            lines=lines,
            where_from_url=url,
        )
        sdocs = []
        if sec is not None:
            spath, slines = sec
            sdocs.append(
                DocBlueprint(
                    doc_id=f"{qid}_v1",
                    rel_path=spath,
                    kind="digital_pdf",
                    lines=slines,
                )
            )
        out.append(
            ScenarioSpec(
                query_id=qid,
                split=_split_for(idx),
                primary_slice="cross_lingual",
                extra_slices=[],
                query_lang=qlang,
                query=qtext,
                primary_doc=pdoc,
                secondary_docs=sdocs,
            )
        )
    return out


def _build_opaque_name() -> list[ScenarioSpec]:
    items = [
        ("de", "Bescheinigung vom Finanzamt über meine Steueridentifikationsnummer", "Downloads/scan_0034.pdf", "digital_pdf",
         ["BUNDESZENTRALAMT FUER STEUERN - MITTEILUNG DER IDENTIFIKATIONSNUMMER", "Bonn, 14.04.2024", "Persönliche elfstellige Zuteilung für Einkommensteuerzwecke und Lohnsteuerabzug."],
         "https://www.elster.de/eportal/bescheide/download"),
        ("de", "Garantiebeleg und Seriennummer meiner Siebträger-Espressomaschine", "Downloads/Dokument (7).pdf", "digital_pdf",
         ["KAUFBELEG UND ZWEIJAEHRIGE HERSTELLERGARANTIE - BARISTA PRO DUALBOILER", "Rechnungsdatum: 22.11.2024", "Gerätenummer: ECM-99481-DE | Zweikreiser Siebträger Edelstahl mit Rotationspumpe."],
         "https://kundenportal.kaffeetechnik-shop.de/belege/download"),
        ("de", "Vergleichstabelle der Krankenversicherungen für Selbstständige", "Downloads/Untitled_final_2.xlsx", "xlsx",
         ["Tarifübersicht PKV vs. Freiwillige GKV 2024", "Monatsbeitrag Selbstbehalt Beitragsrückerstattung Zahnstaffel"],
         None),
        ("en", "architecture notes on avoiding cloud file hydration during background indexing", "Documents/Chaos_Ablage/notes_draft_9.md", "text",
         ["# Filesystem Crawler Notes (2024-10-12)", "Never call open() or read() before checking st_flags & SF_DATALESS on macOS", "and FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS on Windows OneDrive placeholders."],
         None),
        ("de", "Nebenkostenabrechnung mit Guthaben für Heizung und Warmwasser", "Downloads/att_00419.pdf", "digital_pdf",
         ["HAUSVERWALTUNG SONNENHOF - BETRIEBSKOSTENABRECHNUNG ABRECHNUNGSZEITRAUM 2023", "Erstellt am 19.06.2024", "Vorauszahlungen 2.160 EUR abzüglich anteiliger Fernwärme und Wasser ergibt Erstattung 312,50 EUR."],
         None),
        ("de", "Impfschema und Chargennummer der Gelbfieberimpfung vor der Südamerikareise", "Downloads/file_88210.pdf", "digital_pdf",
         ["TROPENINSTITUT REISEMEDIZINISCHE AMBULANZ - IMPFBESCHEINIGUNG", "Datum: 05.02.2024", "Lebendimpfstoff Stamaril gegen Gelbfiebervirus einmalig verabreicht, lebenslange Gültigkeit."],
         None),
        ("en", "benchmarked memory overhead comparing int8 versus fp16 vector quantization", "Downloads/export_03.docx", "docx",
         ["Internal Retrieval Memory Benchmark - October 2024", "Switching 768-dim photo embeddings from float32 to float16 cuts 20k vectors to 30 MB", "while scalar int8 drops resident HNSW graph footprint further with <0.4% Recall@5 delta."],
         None),
        ("de", "Vollmacht zur Paketannahme und Behördengängen für meine Schwester", "Documents/Chaos_Ablage/scan_0091.pdf", "digital_pdf",
         ["ALLGEMEINE VERTRETUNGSVOLLMACHT FUER POSTSENDUNGEN UND AMTSGAENGE", "Wien, am 18.08.2024", "Hiermit bevollmächtige ich meine Schwester, Einschreiben entgegenzunehmen und Anträge einzureichen."],
         None),
        ("de", "Zugangsdaten-freie Anleitung zum Einrichten des Heimnetzwerk-WireGuard-Tunnels", "Downloads/doc_copy_14.html", "text",
         ["<html><body><h1>Heimrouter VPN Setup über UDP Port 51820</h1><p>PersistentKeepalive auf 25 Sekunden setzen für NAT-Traversal hinter Mobilfunk-CGNAT.</p></body></html>"],
         "https://wiki.heimnetz-labor.de/wireguard-cgnat"),
        ("de", " Kostenvoranschlag vom Kieferorthopäden für die Nachtschiene", "Downloads/anhang_2204.pdf", "digital_pdf",
         ["PRAXIS FUER ZAHNHEILKUNDE - HEIL- UND KOSTENPLAN", "22.04.2024", "Individuell gefertigte Aufbissschiene gegen nächtliches Zähneknirschen (Bruxismus) im Oberkiefer."],
         None),
        ("es", "certificado de empadronamiento municipal para abrir cuenta bancaria", "Downloads/tramite_0018.pdf", "digital_pdf",
         ["AYUNTAMIENTO DE GUADALAJARA - VOLANTE DE DOMICILIO Y RESIDENCIA", "Emitido el 09/09/2023", "Acredita residencia habitual en Avenida Vallarta para gestiones administrativas y financieras."],
         "https://tramites.guadalajara.gob.mx/descargas/padron"),
        ("de", "Protokoll der Eigentümerversammlung zur Dachsanierung und Wärmepumpe", "Downloads/protokoll_v3_neu.docx", "docx",
         ["NIEDERSCHRIFT DER ORDENTLICHEN WEG-VERSAMMLUNG VOM 14.05.2024", "TOP 4: Beschluss über Neueindeckung des Steildachs mit Aufdachdämmung sowie Einbau einer Luft-Wasser-Wärmepumpe."],
         None),
        ("en", "slide deck explaining score calibration between lexical BM25 and neural logits", "Downloads/deck_final_final.pptx", "pptx",
         ["Cross-Modal Score Calibration Workshop", "Unbounded BM25 scores [0, inf) cannot be linearly summed with sigmoid cosine logits without temperature scaling fitted on dev."],
         None),
        ("de", "Bestätigung über die Kündigung meines alten Mobilfunkvertrags mit Rufnummernmitnahme", "Downloads/brief_7731.pdf", "digital_pdf",
         ["TELEKOMMUNIKATION MOBIL GMBH - KUENDIGUNGSBESTAETIGUNG UND OPT-IN FREIGABE", "11.09.2024", "Ihre Mobilfunknummer ist ab sofort zur Portierung zu einem neuen Anbieter freigegeben."],
         None),
        ("de", "Rezeptur und Mischungsverhältnis für kalkfreien Badreiniger mit Zitronensäure", "Documents/Chaos_Ablage/notiz_19.txt", "text",
         ["Haushaltsnotiz 12.03.2024: 50 g reine Zitronensäure-Pulver in 500 ml lauwarmem Wasser auflösen + 1 Spritzer Spülmittel gegen Kalkränder."],
         None),
        ("pt", "comprovativo de pagamento de propinas universitarias do semestre de outono", "Downloads/recibo_9042.pdf", "digital_pdf",
         ["UNIVERSIDADE DE LISBOA - TESOURARIA ACADEMICA", "Data: 10 de outubro de 2023", "Liquidacao integral da prestacao de propinas referente ao primeiro semestre letivo."],
         "https://fenix.ulisboa.pt/pagamentos/recibo"),
        ("de", "Prüfbericht vom TÜV zur bestandenen Hauptuntersuchung ohne Mängel", "Downloads/beleg_0114.pdf", "digital_pdf",
         ["TECHNISCHE PRUEFSTELLE SUED - BERICHT UEBER DIE HAUPTUNTERSUCHUNG GEMAESS PARAGRAPH 29 STVZO", "04.07.2024", "Ergebnis: Ohne festgestellte Mängel. Nächste Vorführung Juli 2026. Bremswirkung gleichmäßig."],
         None),
        ("en", "postmortem report on SQLite WAL lock contention during concurrent batch writes", "Downloads/incident_42.md", "text",
         ["# Storage Incident Review (2024-09-29)", "Root cause: multiple reader transactions starved WAL checkpointing; fixed via busy_timeout=5000ms and single writer queue."],
         None),
        ("de", "Spendenquittung für das Kinderhilfswerk zur Absetzung in der Steuererklärung", "Downloads/dokument_551.pdf", "digital_pdf",
         ["ZUENDUNGSBESTAETIGUNG GEMAESS PARAGRAPH 10B ESTG - GEMEINNUETZIGE KINDERHILFE E.V.", "17.12.2024", "Bestätigung über eine Geldzuwendung von 150,00 Euro zur Förderung der Jugendhilfe und Bildung."],
         None),
        ("de", "Packliste für die mehrtägige Hüttenwanderung in den Alpen", "Documents/Chaos_Ablage/liste_neu_2.md", "text",
         ["# Ausrüstung Alpenüberquerung (Juni 2024)", "Hüttenschlafsack Seide, Stirnlampe, Blasenpflaster, Grödel für Altschneefelder, Biwaksack, 2L Trinkblase."],
         None),
    ]

    out: list[ScenarioSpec] = []
    for idx, (qlang, qtext, rpath, kind, lines, url) in enumerate(items):
        qid = f"pub_op_{idx + 1:02d}"
        if kind == "xlsx":
            bp = DocBlueprint(
                doc_id=f"{qid}_primary",
                rel_path=rpath,
                kind="xlsx",
                table_rows=[[lines[0]], lines[1].split()],
                where_from_url=url,
            )
        else:
            bp = DocBlueprint(
                doc_id=f"{qid}_primary",
                rel_path=rpath,
                kind=kind,
                lines=lines,
                where_from_url=url,
            )
        out.append(
            ScenarioSpec(
                query_id=qid,
                split=_split_for(idx),
                primary_slice="opaque_name",
                extra_slices=[],
                query_lang=qlang,
                query=qtext,
                primary_doc=bp,
            )
        )
    return out


def _build_scans_and_doc_photos() -> list[ScenarioSpec]:
    items = [
        ("de", "Eingescannter internationaler Impfpass mit Tetanus-Auffrischung", "Downloads/scan_0101.pdf", "scan_pdf",
         ["INTERNATIONALER IMPFAUSWEIS - CERTIFICAT DE VACCINATION", "Datum: 14.03.2023", "Auffrischungsimpfung Diphtherie Tetanus Pertussis Charge A88412", "Praxis Dr. med. Steinbacher München"]),
        ("de", "Abfotografierter Handwerkerbeleg für die Reparatur der Waschmaschine", "Photos/Handy_Backup_Kopiert_2026/IMG_4802.jpg", "doc_photo",
         ["HAUSGERAETE KUNDENDIENST SCHULZ - QUITTUNG BARZAHLUNG", "Datum: 08.05.2024", "Austausch Laugenpumpe und Türdichtung an Waschvollautomat", "Arbeitszeit und Ersatzteile bezahlt: 178,00 EUR"]),
        ("de", "Gescannte Geburtsurkunde vom Standesamt für den Reisepassantrag", "Documents/Chaos_Ablage/scan_0103.pdf", "scan_pdf",
         ["STANDESAMT STUTTGART - BEGLAUBIGTER REGISTER-AUSZUG GEBURTSURKUNDE", "Ausgestellt am 21.02.2024", "Zur Vorlage bei Pass- und Meldebehörden im Inland"]),
        ("en", "photo of Wi-Fi router sticker showing default gateway IP and WPA3 setup PIN", "Photos/Handy_Backup_Kopiert_2026/IMG_4804.jpg", "doc_photo",
         ["FIBERBOX HOME GATEWAY MODEL AX6000", "Admin Interface: http://192.168.178.1", "Wireless Security Mode: WPA3-SAE Personal", "Device Configuration PIN: 7492-8831"]),
        ("de", "Gescannter Mietkautionsbürgschaftsschein der Bank", "Downloads/scan_0105.pdf", "scan_pdf",
         ["BUERGSCHAFTSURKUNDE FUER MIETKAUTION WOHNRAUM", "Frankfurt, 28.09.2023", "Wir übernehmen hiermit die selbstschuldnerische Bürgschaft bis zum Höchstbetrag von 2.400 EUR"]),
        ("de", "Foto vom Kassenbon über den gekauften externen Monitor im Elektronikmarkt", "Photos/Handy_Backup_Kopiert_2026/WhatsApp Image 2024-10-03 at 16.40.12.jpg", "doc_photo",
         ["TECHNIKMARKT ZENTRUM - KASSENBELEG GARANTIE", "03.10.2024 16:34 Uhr", "27 Zoll 4K IPS USB-C Display Höhenverstellbar", "Summe EUR 429,00 bezahlt mit Girocard"]),
        ("es", "certificado medico escaneado de aptitud fisica para buceo deportivo", "Downloads/scan_0107.pdf", "scan_pdf",
         ["CENTRO DE MEDICINA HIPERBARICA - CERTIFICADO DE APTITUD", "Cozumel, 17 de agosto de 2023", "El paciente no presenta contraindicaciones otorrinolaringologicas ni pulmonares para buceo autonomo"]),
        ("de", "Abfotografiertes Parkticket und Knöllchen aus der Innenstadt von Wien", "Photos/Handy_Backup_Kopiert_2026/IMG_4808.jpg", "doc_photo",
         ["MAGISTRAT DER STADT WIEN - ORGANSTRAFVERFUEGUNG KURZPARKZONE", "12.06.2024 11:18 Uhr", "Abstellen eines mehrspurigen Kraftfahrzeugs ohne gültigen Parkschein", "Strafbetrag: 36,00 Euro zahlbar binnen zwei Wochen"]),
        ("de", "Eingescanntes Arbeitszeugnis vom Praktikum in der Softwareentwicklung", "Documents/Arbeit_Bewerbung/scan_0109.pdf", "scan_pdf",
         ["QUALIFIZIERTES PRAKTIKUMSZEUGNIS - SEARCH INFRASTRUCTURE TEAM", "Berlin, 30.09.2023", "Er entwickelte hochperformante Indexierungs-Pipelines stets zu unserer vollsten Zufriedenheit"]),
        ("en", "photographed dry cleaning claim ticket for winter wool coat", "Photos/Handy_Backup_Kopiert_2026/IMG_4810.jpg", "doc_photo",
         ["EXPRESS TEXTILE CARE & DRY CLEANING RECEIPT", "Drop-off Date: 2024-11-18 | Ticket No. 634", "1x Dark Navy Cashmere Wool Overcoat - Stain Treatment Ready Friday"]),
        ("de", "Gescannter Bescheid über die Befreiung vom Rundfunkbeitrag während des Studiums", "Downloads/scan_0111.pdf", "scan_pdf",
         ["ARD ZDF DEUTSCHLANDRADIO BEITRAGSSERVICE - BEFREIUNGSBESCHEID", "Köln, 09.11.2023", "Befreiung von der Rundfunkbeitragspflicht wegen Bezugs von Ausbildungsförderung BAföG"]),
        ("de", "Foto vom Zählerstand der Gasuhr im Keller beim Wohnungseinzug", "Photos/Handy_Backup_Kopiert_2026/IMG_4812.jpg", "doc_photo",
         ["ABLESEPROTOKOLL ERDGASZAEHLER KELLER LINKS", "Ablesedatum Einzug: 01.04.2024", "Zählernummer: G4-7729104 | Zählerstand: 04819,3 Kubikmeter"]),
        ("de", "Gescannte Bescheinigung über den bestandenen Erste-Hilfe-Kurs für den Führerschein", "Downloads/scan_0113.pdf", "scan_pdf",
         ["ROTES KREUZ KREISVERBAND - TEILNAHMEBESCHEINIGUNG ERSTE HILFE", "19.01.2024", "Neun Unterrichtseinheiten lebensrettende Sofortmaßnahmen gemäß Fahrerlaubnis-Verordnung erfolgreich absolviert"]),
        ("pt", "fotografia da receita medica oftalmologica com graduacao dos oculos", "Photos/Handy_Backup_Kopiert_2026/IMG_4814.jpg", "doc_photo",
         ["CONSULTORIO DE OFTALMOLOGIA LISBOA - PRESCRICAO DE LENTES", "Data: 25/01/2024", "Olho Direito Esferico -1.75 Cilindrico -0.50 | Olho Esquerdo Esferico -2.00 Anti-reflexo"]),
        ("de", "Eingescannter Nachtrag zum Mietvertrag über die Untervermietung eines Zimmers", "Documents/Vertraege_Wohnen/scan_0115.pdf", "scan_pdf",
         ["NACHTRAGSVEREINBARUNG NR. 1 ZUM WOHNRAUMMIETVERTRAG", "02.08.2023", "Der Vermieter erteilt die ausdrückliche Erlaubnis zur befristeten Untervermietung eines Zimmers während des Auslandssemesters"]),
        ("de", "Foto vom Gepäckanhänger und Abholschein der Gepäckaufbewahrung am Bahnhof", "Photos/Handy_Backup_Kopiert_2026/IMG_4816.jpg", "doc_photo",
         ["HAUPTBAHNHOF GEPACKAUFBEWAHRUNG SCHLIESSFACH QUITTUNG", "14.09.2024 | Gang C Fach 118", "Tagesgebühr Großgepäck 6,00 EUR bezahlt - Abholcode 884-219"]),
        ("en", "scanned notarized apostille stamp on university degree certificate", "Documents/Uni_Ausland/scan_0117.pdf", "scan_pdf",
         ["APOSTILLE - CONVENTION DE LA HAYE DU 5 OCTOBRE 1961", "Issued in Munich on 16 July 2024", "Certifies the authenticity of the signature and official seal of the Registrar of the Technical University"]),
        ("de", "Abfotografiertes Rezept vom Hausarzt für Physiotherapie und Krankengymnastik", "Photos/Handy_Backup_Kopiert_2026/IMG_4818.jpg", "doc_photo",
         ["HEILMITTELVERORDNUNG PHYSIOTHERAPIE MUSTER 13", "Ausstellungsdatum: 07.10.2024", "6x Manuelle Therapie wegen LWS-Syndrom und muskulärer Dysbalance"]),
        ("de", "Gescannter Kaufvertrag vom gebrauchten Rennrad von Privat", "Downloads/scan_0119.pdf", "scan_pdf",
         ["PRIVATER KAUFVERTRAG FUER GEBRAUCHTES FAHRRAD", "11.05.2024", "Rahmennummer: CYN-2021-56CM-8812 | Carbon-Rennrad Shimano Ultegra Kaufpreis 1.350 EUR bar erhalten"]),
        ("de", "Foto vom Aushang im Treppenhaus zur geplanten Wasserabsperrung am Dienstag", "Photos/Handy_Backup_Kopiert_2026/IMG_4820.jpg", "doc_photo",
         ["MITTEILUNG DER HAUSVERWALTUNG AN ALLE HAUSBEWOHNER", "Wegen Rohrleitungsarbeiten am Hauptventil wird das Trinkwasser am Dienstag von 09:00 bis 13:00 Uhr abgestellt"]),
    ]

    out: list[ScenarioSpec] = []
    for idx, (qlang, qtext, rpath, kind, lines) in enumerate(items):
        qid = f"pub_sc_{idx + 1:02d}"
        extra = ["opaque_name"] if "scan_" in rpath or "IMG_" in rpath else []
        out.append(
            ScenarioSpec(
                query_id=qid,
                split=_split_for(idx),
                primary_slice="scans_and_doc_photos",
                extra_slices=extra,
                query_lang=qlang,
                query=qtext,
                primary_doc=DocBlueprint(
                    doc_id=f"{qid}_primary",
                    rel_path=rpath,
                    kind=kind,
                    lines=lines,
                ),
            )
        )
    return out


def _build_photos_visual() -> list[ScenarioSpec]:
    items = [
        ("de", "Foto vom braunen Hund im tiefen Schnee vor Tannenbäumen", "Photos/Familie_Unsortiert/IMG_5001.jpg", "dog_in_snow", True),
        ("de", "Sonnenuntergang am Sandstrand mit Palme am Meer", "Photos/Familie_Unsortiert/DSC_0202.jpg", "beach_sunset", True),
        ("de", "Geburtstagskuchen mit brennenden Kerzen draußen im grünen Garten", "Photos/Familie_Unsortiert/IMG_5003.jpg", "birthday_cake_garden", True),
        ("en", "photo of snow-capped mountain peaks above green alpine valley", "Photos/Familie_Unsortiert/DSC_0204.jpg", "snowy_mountains", False),
        ("de", "Rotes Auto geparkt an einer grauen Asphaltstraße", "Photos/Familie_Unsortiert/IMG_5005.jpg", "red_car_street", False),
        ("de", "Weißes Segelboot auf offenem blauem Meer", "Photos/Familie_Unsortiert/DSC_0206.jpg", "sailboat_ocean", True),
        ("en", "glowing campfire flames under starry night sky", "Photos/Familie_Unsortiert/IMG_5007.jpg", "campfire_night", False),
        ("de", "Schlafende rote Katze zusammengerollt auf dem dunkelblauen Sofa", "Photos/Familie_Unsortiert/IMG_5008.jpg", "orange_cat_sofa", True),
        ("es", "foto de un globo aerostatico rojo y amarillo volando en cielo azul", "Photos/Familie_Unsortiert/DSC_0209.jpg", "hot_air_balloon", False),
        ("de", "Salamipizza auf rot-weiß karierter Tischdecke", "Photos/Familie_Unsortiert/IMG_5010.jpg", "pizza_table", False),
        ("de", "Gelbes Fahrrad vor einer roten Backsteinmauer", "Photos/Familie_Unsortiert/IMG_5011.jpg", "yellow_bicycle", False),
        ("pt", "cao castanho brincando na neve com pinheiros ao fundo", "Photos/Familie_Unsortiert/IMG_5012.jpg", "dog_in_snow", False),
        ("en", "tropical ocean sunset reflection with palm tree silhouette", "Photos/Familie_Unsortiert/DSC_0213.jpg", "beach_sunset", False),
        ("es", "pastel de cumpleanos rosa con velas encendidas en el jardin", "Photos/Familie_Unsortiert/IMG_5014.jpg", "birthday_cake_garden", False),
        ("de", "Bunter Heißluftballon am blauen Himmel über einer Wiese", "Photos/Familie_Unsortiert/DSC_0215.jpg", "hot_air_balloon", False),
        ("en", "pepperoni pizza on red and white checkered tablecloth", "Photos/Familie_Unsortiert/IMG_5016.jpg", "pizza_table", False),
        ("de", "Lagerfeuer in der Nacht unter klarem Sternenhimmel", "Photos/Familie_Unsortiert/IMG_5017.jpg", "campfire_night", False),
        ("en", "yellow bicycle leaning against a red brick wall", "Photos/Familie_Unsortiert/IMG_5018.jpg", "yellow_bicycle", False),
        ("pt", "veleiro branco navegando no mar azul sob ceu limpo", "Photos/Familie_Unsortiert/DSC_0219.jpg", "sailboat_ocean", False),
        ("en", "ginger cat curled up sleeping on dark blue couch", "Photos/Familie_Unsortiert/IMG_5020.jpg", "orange_cat_sofa", False),
    ]

    out: list[ScenarioSpec] = []
    for idx, (qlang, qtext, rpath, scene, has_burst) in enumerate(items):
        qid = f"pub_pv_{idx + 1:02d}"
        pdoc = DocBlueprint(
            doc_id=f"{qid}_primary",
            rel_path=rpath,
            kind="visual_photo",
            scene_kind=scene,
        )
        sdocs = []
        if has_burst:
            burst_path = rpath.replace(".jpg", "_burst2.jpg")
            sdocs.append(
                DocBlueprint(
                    doc_id=f"{qid}_burst",
                    rel_path=burst_path,
                    kind="visual_photo",
                    scene_kind=scene,
                )
            )
        out.append(
            ScenarioSpec(
                query_id=qid,
                split=_split_for(idx),
                primary_slice="photos_visual",
                extra_slices=["opaque_name"],
                query_lang=qlang,
                query=qtext,
                primary_doc=pdoc,
                secondary_docs=sdocs,
            )
        )
    return out


def _build_temporal_and_geo() -> list[ScenarioSpec]:
    # All files here get LYING_COPY_MTIME (2026-11-28) on disk so naive mtime filtering fails!
    photo_geo_items = [
        ("de", "Strandfoto aus Cancún Mexiko vom Sommer 2019", "Photos/Handy_Backup_Kopiert_2026/DSC_0482.jpg", "beach_sunset", "2019:07:18 18:45:12", (21.1619, -86.8515), "2023:08:10 18:20:00"),
        ("de", "Bergwanderung Foto aus Innsbruck Österreich im Winter 2021", "Photos/Handy_Backup_Kopiert_2026/DSC_0484.jpg", "snowy_mountains", "2021:01:24 13:15:00", (47.2692, 11.4041), "2024:02:11 11:00:00"),
        ("de", "Segelboot Foto vor Lissabon Portugal aus dem Herbst 2023", "Photos/Handy_Backup_Kopiert_2026/IMG_5303.jpg", "sailboat_ocean", "2023:10:08 16:10:44", (38.7223, -9.1393), None),
        ("en", "pizza dinner photo taken in Florence Italy in May 2022", "Photos/Handy_Backup_Kopiert_2026/IMG_5304.jpg", "pizza_table", "2022:05:19 20:35:09", (43.7696, 11.2558), None),
        ("de", "Geburtstagskuchen im Garten aus Guadalajara Mexiko 2023", "Photos/Handy_Backup_Kopiert_2026/IMG_5305.jpg", "birthday_cake_garden", "2023:09:12 17:05:30", (20.6774, -103.3475), None),
        ("de", "Hund im Schnee Foto aus München vom Januar 2020", "Photos/Handy_Backup_Kopiert_2026/IMG_5306.jpg", "dog_in_snow", "2020:01:15 10:22:00", (48.1351, 11.5820), "2024:01:09 10:00:00"),
        ("en", "yellow bicycle photo from Amsterdam trip in April 2019", "Photos/Handy_Backup_Kopiert_2026/DSC_0490.jpg", "yellow_bicycle", "2019:04:21 14:50:11", (52.3676, 4.9041), None),
        ("de", "Heißluftballon Foto aus Kappadokien Türkei 2021", "Photos/Handy_Backup_Kopiert_2026/DSC_0492.jpg", "hot_air_balloon", "2021:09:04 06:32:18", (38.6431, 34.8289), None),
        ("es", "foto de fogata nocturna en Bariloche Argentina de febrero 2022", "Photos/Handy_Backup_Kopiert_2026/IMG_5309.jpg", "campfire_night", "2022:02:14 22:40:00", (-41.1335, -71.3103), None),
        ("de", "Strand Sonnenuntergang in Rio de Janeiro Brasilien März 2024", "Photos/Handy_Backup_Kopiert_2026/DSC_0495.jpg", "beach_sunset", "2024:03:09 18:12:55", (-22.9068, -43.1729), None),
    ]

    doc_temporal_items = [
        ("de", "Einkommensteuerbescheid für das Veranlagungsjahr 2019", "Documents/Steuern_Finanzen/bescheid_kopie_a.pdf", "20200615090000",
         ["FINANZAMT MUENCHEN - EINKOMMENSTEUERBESCHEID FUER 2019", "Ausfertigungsdatum: 15. Juni 2020", "Festgesetzte Einkommensteuer für das Kalenderjahr 2019: Erstattung 642,10 EUR."],
         ("Documents/Steuern_Finanzen/bescheid_kopie_b.pdf", ["FINANZAMT MUENCHEN - EINKOMMENSTEUERBESCHEID FUER 2022", "Ausfertigungsdatum: 18. Juli 2023", "Festgesetzte Einkommensteuer für das Kalenderjahr 2022: Nachzahlung 120,00 EUR."])),
        ("de", "Jahresrückblick und Umsatztabelle aus dem Geschäftsjahr 2018", "Documents/Steuern_Finanzen/jahresabschluss_archiv1.pdf", "20190210110000",
         ["JAHRESABSCHLUSS UND EINNAHMEN-UEBERSCHUSS-RECHNUNG 2018", "Stichtag: 31. Dezember 2018", "Betriebseinnahmen Freelance Softwareberatung 2018 gesamt: 28.400 EUR."],
         None),
        ("en", "lease renewal addendum signed in summer 2020", "Documents/Vertraege_Wohnen/addendum_migrated.pdf", "20200720140000",
         ["LEASE EXTENSION ADDENDUM - EFFECTIVE JULY 20, 2020", "Signed on 20 July 2020", "Monthly base rent remains frozen for twenty-four months starting August 2020."],
         None),
        ("de", "Immatrikulationsbescheinigung vom Wintersemester 2017", "Documents/Uni_Ausland/studium_archiv_01.pdf", "20171012083000",
         ["TECHNISCHE UNIVERSITAET - STUDIENBESCHEINIGUNG WINTERSEMESTER 2017/2018", "Ausgestellt am 12. Oktober 2017", "Erstsemester Bachelor Informatik Hochschulsemester 1."],
         ("Documents/Uni_Ausland/studium_archiv_02.pdf", ["TECHNISCHE UNIVERSITAET - STUDIENBESCHEINIGUNG SOMMERSEMESTER 2021", "Ausgestellt am 14. April 2021", "Bachelor Informatik Hochschulsemester 8."])),
        ("de", "Flugbuchung und Reiseplan nach Tokio aus dem Herbst 2022", "Documents/Reisen/itinerary_saved.pdf", "20221019090000",
         ["ELECTRONIC TICKET RECEIPT - TOKYO HANEDA AUTUMN 2022", "Booking Date: 19 October 2022", "Departure Munich MUC -> Tokyo HND Flight NH276 on 03 November 2022."],
         None),
        ("de", "Krankenkassen-Beitragsbescheinigung für das Jahr 2021", "Documents/Steuern_Finanzen/kk_nachweis_alt.pdf", "20220204100000",
         ["TECHNIKER GESUNDHEITSKASSE - FINANZAMTSBESCHEINIGUNG BEITRAEGE 2021", "04. Februar 2022", "Geleistete Kranken- und Pflegeversicherungsbeiträge im Kalenderjahr 2021: 1.384,20 EUR."],
         None),
        ("es", "contrato de practicas profesionales del verano de 2019 en Madrid", "Documents/Arbeit_Bewerbung/convenio_practicas_copia.pdf", "20190603100000",
         ["CONVENIO DE COOPERACION EDUCATIVA - VERANO 2019", "Madrid, 03 de junio de 2019", "Practicas curriculares en ingenieria de datos del 15 de junio al 15 de septiembre de 2019."],
         None),
        ("de", "Nebenkostenabrechnung aus dem Corona-Jahr 2020", "Documents/Vertraege_Wohnen/bk_alt_kopie.pdf", "20210528090000",
         ["BETRIEBSKOSTENABRECHNUNG FUER DEN ZEITRAUM 01.01.2020 BIS 31.12.2020", "Erstellt am 28. Mai 2021", "Heizkosten und Hausreinigung für das Abrechnungsjahr 2020."],
         None),
        ("en", "conference travel reimbursement claim from December 2023 in Vienna", "Documents/Arbeit_Bewerbung/reisekosten_archiv.pdf", "20231214160000",
         ["TRAVEL EXPENSE REIMBURSEMENT - VIENNA IR WORKSHOP DECEMBER 2023", "Submitted: 14 December 2023", "Rail ticket Munich-Vienna return and two hotel nights near Karlsplatz."],
         None),
        ("de", "Stromtarif-Preisgarantie aus dem Frühjahr 2022", "Documents/Vertraege_Wohnen/strom_garantie_kopie.pdf", "20220318110000",
         ["STADTWERKE OEKOSTROM - VERTRAGSBESTAETIGUNG MIT PREISGARANTIE MAERZ 2022", "18. März 2022", "Arbeitspreis 28,4 Cent pro Kilowattstunde garantiert bis März 2024."],
         None),
    ]

    out: list[ScenarioSpec] = []
    # Interleave photo_geo and doc_temporal so both dev (first 5) and test (next 15) cover both!
    combined = []
    for i in range(10):
        combined.append(("photo", photo_geo_items[i]))
        combined.append(("doc", doc_temporal_items[i]))

    for idx, (mode, payload) in enumerate(combined):
        qid = f"pub_tg_{idx + 1:02d}"
        if mode == "photo":
            qlang, qtext, rpath, scene, edt, gps, wrong_year_dt = payload
            pdoc = DocBlueprint(
                doc_id=f"{qid}_primary",
                rel_path=rpath,
                kind="visual_photo",
                scene_kind=scene,
                mtime_epoch=LYING_COPY_MTIME,
                exif_dt=edt,
                exif_gps=gps,
            )
            sdocs = []
            if wrong_year_dt:
                sdocs.append(
                    DocBlueprint(
                        doc_id=f"{qid}_other_year",
                        rel_path=rpath.replace(".jpg", "_alt.jpg"),
                        kind="visual_photo",
                        scene_kind=scene,
                        mtime_epoch=LYING_COPY_MTIME,
                        exif_dt=wrong_year_dt,
                        exif_gps=gps,
                    )
                )
            extra = ["photos_visual", "opaque_name"]
        else:
            qlang, qtext, rpath, cdate, lines, sec = payload
            pdoc = DocBlueprint(
                doc_id=f"{qid}_primary",
                rel_path=rpath,
                kind="digital_pdf",
                lines=lines,
                mtime_epoch=LYING_COPY_MTIME,
                pdf_creation_compact=cdate,
            )
            sdocs = []
            if sec:
                spath, slines = sec
                sdocs.append(
                    DocBlueprint(
                        doc_id=f"{qid}_other_year",
                        rel_path=spath,
                        kind="digital_pdf",
                        lines=slines,
                        mtime_epoch=LYING_COPY_MTIME,
                    )
                )
            extra = []

        out.append(
            ScenarioSpec(
                query_id=qid,
                split=_split_for(idx),
                primary_slice="temporal_and_geo",
                extra_slices=extra,
                query_lang=qlang,
                query=qtext,
                primary_doc=pdoc,
                secondary_docs=sdocs,
            )
        )
    return out


def _build_exact_nav() -> list[ScenarioSpec]:
    items = [
        ("de", "Steuerbescheid_2024.pdf", "Documents/Steuern_Finanzen/Steuerbescheid_2024.pdf", "digital_pdf",
         ["EINKOMMENSTEUERBESCHEID 2024 - AKTENZEICHEN 148/229/40912", "Festgesetzte Steuer 2024."]),
        ("en", "package.json", "Projects/webapp-frontend/package.json", "text",
         ['{\n  "name": "@felix/spotlight-overlay-ui",\n  "version": "0.4.2",\n  "private": true\n}']),
        ("en", "Cargo.toml", "Projects/search-engine/Cargo.toml", "text",
         ['[package]\nname = "hybrid-bm25f-lab"\nversion = "0.2.0"\nedition = "2021"\n']),
        ("en", "fn calibrate_cross_modal_logits", "Projects/search-engine/src/fusion.rs", "text",
         ["pub fn calibrate_cross_modal_logits(text_logit: f32, siglip_score: f32, temp: f32) -> f32 {", "    (text_logit / temp).tanh() * 0.65 + siglip_score * 0.35", "}"]),
        ("de", "Lebenslauf_Felix_2026.pdf", "Documents/Arbeit_Bewerbung/Lebenslauf_Felix_2026.pdf", "digital_pdf",
         ["LEBENSLAUF - SEARCH & RETRIEVAL ENGINEERING", "Schwerpunkte: Rust, ONNX Runtime, Tantivy BM25F, Cross-Modal Reranking."]),
        ("en", "docker-compose.telemetry-off.yml", "Projects/search-engine/docker-compose.telemetry-off.yml", "text",
         ["services:\n  bench-runner:\n    environment:\n      - HF_HUB_OFFLINE=1\n      - ORT_DISABLE_TELEMETRY=1"]),
        ("de", "INV-2024-88412", "Documents/Steuern_Finanzen/Rechnung_Serverhosting_Dez24.pdf", "digital_pdf",
         ["RECHNUNG NR. INV-2024-88412 VOM 02.12.2024", "Dedizierter Root-Server NVMe Backup Storage Monatsgebühr 39,00 EUR."]),
        ("en", "class OfflineKdTreeGeocoder", "Projects/search-engine/python/geocoder.py", "text",
         ["class OfflineKdTreeGeocoder:", "    def lookup_nearest_city(self, lat: float, lon: float) -> str:", "        return 'Guadalajara, Jalisco, Mexiko'"]),
        ("de", "Reisepass_Scan_2025.pdf", "Documents/Reisen/Reisepass_Scan_2025.pdf", "digital_pdf",
         ["REISEPASS KOPIE NOTFALLDOKUMENT", "Gültig bis 14.08.2034 - Ausstellungsbehörde Stadt München."]),
        ("en", "ERR_SQLCIPHER_HMAC_MISMATCH", "Projects/search-engine/src/errors.rs", "text",
         ['pub const ERR_SQLCIPHER_HMAC_MISMATCH: &str = "E_CIPHER_0042: page 1 HMAC verification failed";']),
        ("de", "AZ-409-221-B", "Documents/Vertraege_Wohnen/Schreiben_Hausverwaltung_Nov24.pdf", "digital_pdf",
         ["UNSER ZEICHEN: AZ-409-221-B", "Freigabe der Mietkaution nach ordnungsgemäßer Wohnungsrückgabe."]),
        ("en", "tsconfig.strict.json", "Projects/webapp-frontend/tsconfig.strict.json", "text",
         ['{\n  "compilerOptions": { "strict": true, "noUncheckedIndexedAccess": true }\n}']),
        ("de", "Mietvertrag_Hauptstrasse_14.pdf", "Documents/Vertraege_Wohnen/Mietvertrag_Hauptstrasse_14.pdf", "digital_pdf",
         ["WOHNRAUMMIETVERTRAG HAUPTSTRASSE 14", "Mietbeginn 01.05.2024 Kaltmiete 940 EUR."]),
        ("en", "MATRYOSHKA_TRUNCATE_DIM_512", "Projects/search-engine/src/embed.rs", "text",
         ["pub const MATRYOSHKA_TRUNCATE_DIM_512: usize = 512;", "pub fn l2_normalize_prefix(vec: &mut [f32]) {}"]),
        ("de", "BAfoeG_Bescheid_WS24.pdf", "Documents/Uni_Ausland/BAfoeG_Bescheid_WS24.pdf", "digital_pdf",
         ["AMT FUER AUSBILDUNGSFOERDERUNG - BEWILLIGUNGSBESCHEID WS 2024/25", "Förderungsnummer 991-04-2281."]),
        ("en", "useQuickLookPreview.ts", "Projects/webapp-frontend/src/hooks/useQuickLookPreview.ts", "text",
         ["export function useQuickLookPreview(selectedPath: string | null) {", "  // Triggers native spacebar QuickLook overlay via Tauri IPC", "}"]),
        ("de", "Krankenkasse_Mitgliedsbescheinigung_2025.pdf", "Documents/Gesundheit/Krankenkasse_Mitgliedsbescheinigung_2025.pdf", "digital_pdf",
         ["MITGLIEDSBESCHEINIGUNG ZUR VORLAGE BEIM ARBEITGEBER 2025", "Versichertennummer K884920114."]),
        ("en", "schema_v1_migrations.sql", "Projects/search-engine/migrations/schema_v1_migrations.sql", "text",
         ["CREATE TABLE content_blobs (content_blake3 TEXT PRIMARY KEY, identity_header TEXT NOT NULL);"]),
        ("de", "Stromvertrag_Stadtwerke_2025.pdf", "Documents/Vertraege_Wohnen/Stromvertrag_Stadtwerke_2025.pdf", "digital_pdf",
         ["VERTRAGSBESTAETIGUNG STADTWERKE OEKOSTROM 2025", "Zählpunktbezeichnung DE00091827364500000012."]),
        ("en", "PRIO_DARWIN_BG", "Projects/search-engine/src/macos_qos.rs", "text",
         ["const PRIO_DARWIN_BG: i32 = 0x1000;", "// Throttles background indexing disk IO and schedules onto efficiency cores"]),
    ]

    out: list[ScenarioSpec] = []
    for idx, (qlang, qtext, rpath, kind, lines) in enumerate(items):
        qid = f"pub_en_{idx + 1:02d}"
        out.append(
            ScenarioSpec(
                query_id=qid,
                split=_split_for(idx),
                primary_slice="exact_nav",
                extra_slices=[],
                query_lang=qlang,
                query=qtext,
                primary_doc=DocBlueprint(
                    doc_id=f"{qid}_primary",
                    rel_path=rpath,
                    kind=kind,
                    lines=lines,
                ),
            )
        )
    return out
