//! Windows.Media.Ocr against the real OS (FEL-239). Synthetic data only; everything is generated here.
//! CI runs these with `--show-output`, so languages, code page and timings are in the log.
use super::*;

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

/// `Garten`, `Rechnung`, `Betrag` must be read by any Latin-script engine, the umlaut words only by a German one.
const TEXT: &str = "Rechnung Garten\nGröße Straße Öl\nBetrag 4711";
const PLAIN_WORDS: [&str; 4] = ["Rechnung", "Garten", "Betrag", "4711"];
const UMLAUT_WORDS: [&str; 3] = ["Größe", "Straße", "Öl"];
const JPEG_SIZE: (u32, u32) = (1240, 700);

/// Runs `script` the way the OCR does, plus the child's exit status and messages for the test log.
fn run(script: &str, path: &Path) -> String {
    let out = powershell_command(script, path).output().unwrap();
    println!("exit: {}, stderr: {}", out.status, String::from_utf8_lossy(&out.stderr).trim());
    println!("stdout bytes: {:02x?}", out.stdout);
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The OCR's own script up to the opened `$file`, so this tests exactly the call the OCR makes.
fn opened_file_name(path: &Path) -> String {
    let (open_file, _) = WINDOWS_OCR_IMAGE_SCRIPT.split_once("$stream = ").unwrap();
    run(&format!("{open_file} Write-Output $file.Name"), path)
}

/// A file in a folder with an umlaut and spaces.
fn file_in_umlaut_folder(root: &Path) -> PathBuf {
    let dir = root.join("Fotos Größe Übersicht");
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("scan 1.txt");
    std::fs::write(&file, "x").unwrap();
    file
}

fn draw_jpeg(text: &str, out: &Path) {
    let (w, h) = JPEG_SIZE;
    let script = format!(
        "$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName System.Drawing; \
         $b = New-Object System.Drawing.Bitmap({w}, {h}); \
         $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::White); \
         $f = New-Object System.Drawing.Font('Arial', 60); \
         $g.DrawString($env:OCR_TEST_TEXT, $f, [System.Drawing.Brushes]::Black, [single]60, [single]60); \
         $g.Dispose(); $b.Save($env:OCR_TEST_OUT, [System.Drawing.Imaging.ImageFormat]::Jpeg)"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .env("OCR_TEST_TEXT", text)
        .env("OCR_TEST_OUT", out)
        .output()
        .unwrap();
    assert!(out.status.success(), "could not draw the test image: {}", String::from_utf8_lossy(&out.stderr));
}

/// One-page PDF that holds only the JPEG, like a scan without a text layer.
fn write_scan_pdf(jpeg: &Path, pdf: &Path) {
    let jpeg = std::fs::read(jpeg).unwrap();
    let (w, h) = JPEG_SIZE;
    let (page_w, page_h) = (595, 595 * h / w);
    let content = format!("q {page_w} 0 0 {page_h} 0 0 cm /I Do Q");
    let mut image = format!(
        "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB \
         /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
        jpeg.len()
    )
    .into_bytes();
    image.extend(&jpeg);
    image.extend(b"\nendstream");
    let objects: [Vec<u8>; 5] = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w} {page_h}] /Contents 4 0 R \
             /Resources << /XObject << /I 5 0 R >> >> >>"
        )
        .into_bytes(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).into_bytes(),
        image,
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, body) in objects.iter().enumerate() {
        xref += &format!("{:010} 00000 n \n", out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    out.extend(xref.bytes());
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1).bytes());
    std::fs::write(pdf, out).unwrap();
}

/// Logs the machine's OCR languages; true if the engine the OCR uses reads German.
fn engine_is_german() -> bool {
    let script = "[Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime] | Out-Null; \
         $e = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages(); \
         if ($e) { Write-Output $e.RecognizerLanguage.LanguageTag } else { Write-Output 'none' }; \
         Write-Output (@([Windows.Media.Ocr.OcrEngine]::AvailableRecognizerLanguages | ForEach-Object { $_.LanguageTag }) -join ',')";
    let out = run(script, Path::new("unused"));
    let mut lines = out.lines().map(str::trim);
    let used = lines.next().unwrap_or("none").to_string();
    println!("OCR LANGUAGES installed: [{}], used by the OCR: {used}", lines.next().unwrap_or(""));
    used.starts_with("de")
}

fn assert_reads_test_text(text: &str) {
    for word in PLAIN_WORDS {
        assert!(text.contains(word), "{word:?} missing in {text:?}");
    }
    if engine_is_german() {
        for word in UMLAUT_WORDS {
            assert!(text.contains(word), "{word:?} missing in {text:?}");
        }
    } else {
        println!("NOT CHECKED: no German OCR language here, so umlaut words were not compared. Read: {text:?}");
    }
}

fn assert_error_without_file_name(result: Result<OcrOutput>, file_name: &str) {
    match result {
        Ok(out) => panic!("a broken file was reported as success with {} words", out.word_count),
        Err(e) => {
            println!("error: {e:#}");
            assert!(!format!("{e:#}").contains(file_name), "the error names the file: {e:#}");
        }
    }
}

// Suspicion 1: paths from `canonicalize` (`\\?\C:\...`).

#[test]
fn storage_file_opens_a_plain_path() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(opened_file_name(&file_in_umlaut_folder(dir.path())), "scan 1.txt");
}

#[test]
fn storage_file_opens_a_canonicalized_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(file_in_umlaut_folder(dir.path())).unwrap();
    assert!(path.to_string_lossy().starts_with(r"\\?\"), "test premise");
    assert_eq!(opened_file_name(&path), "scan 1.txt");
}

/// Uses the `C$` admin share, so it needs an administrator (the CI runner is one).
#[test]
fn storage_file_opens_a_canonicalized_network_path() {
    let dir = tempfile::tempdir().unwrap();
    let local = std::fs::canonicalize(file_in_umlaut_folder(dir.path())).unwrap();
    let local = local.to_string_lossy().replacen(r"\\?\", "", 1);
    let share = PathBuf::from(format!(r"\\localhost\{}", local.replacen(':', "$", 1)));
    println!("plain network path: {:?}", opened_file_name(&share));
    let path = std::fs::canonicalize(&share).expect("admin share C$ reachable");
    assert!(path.to_string_lossy().starts_with(r"\\?\UNC\"), "test premise");
    assert_eq!(opened_file_name(&path), "scan 1.txt");
}

// Suspicion 2: umlauts in the child's output.

#[test]
fn child_output_keeps_umlauts() {
    let chcp = |args: &[&str]| {
        let out = Command::new("chcp.com").args(args).output().unwrap();
        println!("chcp {args:?}: {}", String::from_utf8_lossy(&out.stdout).trim());
    };
    chcp(&[]);
    chcp(&["850"]); // what a German PC has; a UTF-8 console on the runner would hide the bug
    let text = "Größe Straße Öl";
    assert_eq!(run(&format!("Write-Output $env:{OCR_PATH_ENV}"), Path::new(text)), text);
}

// Suspicion 3: broken files must be errors, not empty text.

#[test]
fn broken_image_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kaputt.png");
    std::fs::write(&path, "not an image").unwrap();
    assert_error_without_file_name(PlatformOcrAdapter.recognize_image(&path), "kaputt");
}

#[test]
fn broken_pdf_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kaputt.pdf");
    std::fs::write(&path, "%PDF-1.4 not a pdf").unwrap();
    assert_error_without_file_name(PlatformOcrAdapter.recognize_pdf_pages(&path, &[1]), "kaputt");
}

/// The counterpart: a photo without text is a success with no words.
#[test]
fn image_without_text_is_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("leer.jpg");
    draw_jpeg("", &path);
    assert_eq!(PlatformOcrAdapter.recognize_image(&path).unwrap().word_count, 0);
}

// Real OCR, on plain paths so suspicion 1 cannot hide the result.

#[test]
fn reads_text_from_an_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bild.jpg");
    draw_jpeg(TEXT, &path);
    let mut text = String::new();
    for run in 1..=3 {
        let start = Instant::now();
        text = PlatformOcrAdapter.recognize_image(&path).unwrap().full_text;
        println!("OCR TIME image, run {run}: {} ms", start.elapsed().as_millis());
    }
    assert_reads_test_text(&text);
}

/// Longer than any console line, so a wrap at the console width would show up as a line break.
#[test]
fn long_text_is_not_wrapped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lang.jpg");
    draw_jpeg(&["Rechnung Garten Betrag"; 6].join("\n"), &path);
    let text = PlatformOcrAdapter.recognize_image(&path).unwrap().full_text;
    assert!(text.len() > 120 && !text.contains('\n'), "{text:?}");
}

#[test]
fn reads_text_from_a_scanned_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let (jpeg, pdf) = (dir.path().join("seite.jpg"), dir.path().join("scan.pdf"));
    draw_jpeg(TEXT, &jpeg);
    write_scan_pdf(&jpeg, &pdf);
    // The plain script output first: `recognize_pdf_pages` does not pass on the child's error text.
    run(&windows_ocr_pdf_script("0"), &pdf);
    let start = Instant::now();
    let text = PlatformOcrAdapter.recognize_pdf_pages(&pdf, &[1]).unwrap().full_text;
    println!("OCR TIME PDF, one page: {} ms", start.elapsed().as_millis());
    assert_reads_test_text(&text);
}
