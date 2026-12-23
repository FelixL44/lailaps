use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrBlock {
    pub text: String,
    pub confidence: f32,
    /// Normalized bounding box `[x, y, width, height]` in `[0.0, 1.0]`.
    pub bbox_norm: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrOutput {
    pub full_text: String,
    pub word_count: usize,
    pub mean_confidence: f32,
    pub blocks: Vec<OcrBlock>,
    pub engine: String,
}

/// Adapter #2: OS-native fast OCR (macOS Apple Vision + PDFKit / Windows.Media.Ocr + RapidOCR fallback).
pub trait OcrEngine: Send + Sync {
    fn engine_name(&self) -> &'static str;

    fn supported_languages(&self) -> &'static [&'static str] {
        &["de", "en", "es", "pt"]
    }

    /// Recognizes text on an image/photo file. Uses a fast text-presence gate where supported
    /// so text-free family/vacation photos return in ~2–10 ms without expensive language decoding.
    fn recognize_image(&self, path: &Path) -> Result<OcrOutput>;

    /// Recognizes text on specific 1-based pages of a scanned PDF document.
    fn recognize_pdf_pages(&self, path: &Path, pages_1based: &[u32]) -> Result<OcrOutput>;
}

pub struct PlatformOcrAdapter;

impl OcrEngine for PlatformOcrAdapter {
    fn engine_name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "apple-vision"
        }
        #[cfg(target_os = "windows")]
        {
            "windows-media-ocr"
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            "stub-ocr"
        }
    }

    fn recognize_image(&self, path: &Path) -> Result<OcrOutput> {
        #[cfg(target_os = "macos")]
        {
            return macos_ocr_image(path, true);
        }

        #[cfg(target_os = "windows")]
        {
            return windows_ocr_image(path);
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            bail!("No native OCR engine compiled for this target OS ({})", path.display())
        }
    }

    fn recognize_pdf_pages(&self, path: &Path, pages_1based: &[u32]) -> Result<OcrOutput> {
        #[cfg(target_os = "macos")]
        {
            return macos_ocr_pdf_pages(path, pages_1based);
        }

        #[cfg(target_os = "windows")]
        {
            return windows_ocr_pdf_pages(path, pages_1based);
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = pages_1based;
            bail!("No native PDF OCR engine compiled for this target OS ({})", path.display())
        }
    }
}

pub fn default_ocr_engine() -> Box<dyn OcrEngine> {
    Box::new(PlatformOcrAdapter)
}

fn count_meaningful_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|tok| tok.chars().any(|c| c.is_alphanumeric()))
        .count()
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn indexer_macos_vision_ocr_image(
        utf8_path: *const libc::c_char,
        use_fast_gate: libc::c_int,
        out_confidence: *mut f32,
    ) -> *mut libc::c_char;

    fn indexer_macos_vision_ocr_pdf_page(
        utf8_path: *const libc::c_char,
        page_number_1based: u32,
        out_confidence: *mut f32,
    ) -> *mut libc::c_char;

    fn indexer_macos_free_cstring(ptr: *mut libc::c_char);
}

#[cfg(target_os = "macos")]
fn macos_ocr_image(path: &Path, use_fast_gate: bool) -> Result<OcrOutput> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_os_str().as_bytes())
        .with_context(|| format!("Invalid path bytes for {}", path.display()))?;
    let mut conf: f32 = 0.0;

    // SAFETY: `c_path` is NUL-terminated; returned heap pointer is owned and freed below.
    let raw_ptr = unsafe {
        indexer_macos_vision_ocr_image(c_path.as_ptr(), i32::from(use_fast_gate), &mut conf)
    };
    if raw_ptr.is_null() {
        bail!("Apple Vision failed to decode image {}", path.display());
    }
    // SAFETY: Non-null NUL-terminated UTF-8 string allocated by `dup_nsstring_utf8`.
    let full_text = unsafe {
        let s = CStr::from_ptr(raw_ptr).to_string_lossy().into_owned();
        indexer_macos_free_cstring(raw_ptr);
        s
    };

    let word_count = count_meaningful_words(&full_text);
    Ok(OcrOutput {
        full_text,
        word_count,
        mean_confidence: conf,
        blocks: Vec::new(),
        engine: "apple-vision".to_string(),
    })
}

#[cfg(target_os = "macos")]
fn macos_ocr_pdf_pages(path: &Path, pages_1based: &[u32]) -> Result<OcrOutput> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_os_str().as_bytes())
        .with_context(|| format!("Invalid path bytes for {}", path.display()))?;

    let mut page_texts = Vec::with_capacity(pages_1based.len());
    let mut conf_sum = 0.0f32;
    let mut conf_n = 0usize;

    for &page_no in pages_1based {
        let mut conf = 0.0f32;
        // SAFETY: `c_path` is valid C string; returned buffer is freed immediately.
        let raw_ptr =
            unsafe { indexer_macos_vision_ocr_pdf_page(c_path.as_ptr(), page_no, &mut conf) };
        if raw_ptr.is_null() {
            continue;
        }
        // SAFETY: Valid NUL-terminated heap string from Objective-C shim.
        let page_str = unsafe {
            let s = CStr::from_ptr(raw_ptr).to_string_lossy().into_owned();
            indexer_macos_free_cstring(raw_ptr);
            s
        };
        let trimmed = page_str.trim();
        if !trimmed.is_empty() {
            page_texts.push(trimmed.to_string());
            conf_sum += conf;
            conf_n += 1;
        }
    }

    let full_text = page_texts.join("\n\n");
    let word_count = count_meaningful_words(&full_text);
    let mean_confidence = if conf_n > 0 {
        conf_sum / (conf_n as f32)
    } else {
        0.0
    };

    Ok(OcrOutput {
        full_text,
        word_count,
        mean_confidence,
        blocks: Vec::new(),
        engine: "apple-vision-pdfkit".to_string(),
    })
}

/// Env var that carries the file path into the PowerShell child. The path never goes into the
/// script text: PowerShell also treats U+2018..U+201B as quotes, so escaping `'` is not enough.
#[cfg(any(target_os = "windows", test))]
const OCR_PATH_ENV: &str = "INDEXER_OCR_PATH";

/// Runs before every script. Without `Stop`, PowerShell exits 0 although a call threw; without the
/// encoding, it writes in the console's OEM code page and umlauts are lost.
#[cfg(any(target_os = "windows", test))]
const POWERSHELL_PRELUDE: &str = "$ErrorActionPreference = 'Stop'; \
         [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false; ";

#[cfg(any(target_os = "windows", test))]
fn powershell_command(script: &str, path: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &format!("{POWERSHELL_PRELUDE}{script}")])
        .env(OCR_PATH_ENV, crate::strip_verbatim_prefix(path));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A console of its own: the prelude would otherwise switch the user's terminal to UTF-8 for good.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// `[Console]::Out` instead of `Write-Output`, which may wrap long text at the console width, mid-word.
#[cfg(any(target_os = "windows", test))]
const WINDOWS_OCR_IMAGE_SCRIPT: &str = "Add-Type -AssemblyName System.Runtime.WindowsRuntime; \
         $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]; \
         Function Await($WinRtTask, $ResultType) { $asTask = $asTaskGeneric.MakeGenericMethod($ResultType); $netTask = $asTask.Invoke($null, @($WinRtTask)); $netTask.Wait(-1) | Out-Null; $netTask.Result }; \
         [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime] | Out-Null; \
         [Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics,ContentType=WindowsRuntime] | Out-Null; \
         [Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime] | Out-Null; \
         $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($env:INDEXER_OCR_PATH)) ([Windows.Storage.StorageFile]); \
         $stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream]); \
         $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder]); \
         $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap]); \
         $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages(); \
         $res = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult]); \
         [Console]::Out.WriteLine($res.Text)";

#[cfg(target_os = "windows")]
fn windows_ocr_image(path: &Path) -> Result<OcrOutput> {
    run_windows_ocr(WINDOWS_OCR_IMAGE_SCRIPT, path, "windows-media-ocr")
}

#[cfg(target_os = "windows")]
fn windows_ocr_pdf_pages(path: &Path, pages_1based: &[u32]) -> Result<OcrOutput> {
    let page_indices: Vec<String> = pages_1based
        .iter()
        .filter(|&&p| p >= 1)
        .map(|&p| (p - 1).to_string())
        .collect();
    if page_indices.is_empty() {
        return Ok(OcrOutput {
            full_text: String::new(),
            word_count: 0,
            mean_confidence: 0.0,
            blocks: Vec::new(),
            engine: "windows-data-pdf-ocr".to_string(),
        });
    }
    run_windows_ocr(&windows_ocr_pdf_script(&page_indices.join(",")), path, "windows-data-pdf-ocr")
}

#[cfg(target_os = "windows")]
fn run_windows_ocr(script: &str, path: &Path, engine: &str) -> Result<OcrOutput> {
    let out = powershell_command(script, path)
        .output()
        .with_context(|| format!("Failed to execute {engine}"))?;
    if !out.status.success() {
        // No path and no stderr: file names are private and must not end up in logs.
        bail!("{engine} failed ({})", out.status);
    }
    let full_text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let word_count = count_meaningful_words(&full_text);
    Ok(OcrOutput {
        full_text,
        word_count,
        mean_confidence: if word_count > 0 { 0.85 } else { 0.0 },
        blocks: Vec::new(),
        engine: engine.to_string(),
    })
}

/// `pages_csv` is digits and commas built from `u32`s, never user text. A page that fails is skipped,
/// as on macOS; only when every page fails is the PDF an error.
#[cfg(any(target_os = "windows", test))]
fn windows_ocr_pdf_script(pages_csv: &str) -> String {
    format!(
        "Add-Type -AssemblyName System.Runtime.WindowsRuntime; \
         $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }})[0]; \
         $asTaskAction = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' }})[0]; \
         Function Await($WinRtTask, $ResultType) {{ $asTask = $asTaskGeneric.MakeGenericMethod($ResultType); $netTask = $asTask.Invoke($null, @($WinRtTask)); $netTask.Wait(-1) | Out-Null; $netTask.Result }}; \
         [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime] | Out-Null; \
         [Windows.Data.Pdf.PdfDocument,Windows.Data.Pdf,ContentType=WindowsRuntime] | Out-Null; \
         [Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics,ContentType=WindowsRuntime] | Out-Null; \
         [Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime] | Out-Null; \
         $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($env:INDEXER_OCR_PATH)) ([Windows.Storage.StorageFile]); \
         $pdf = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument]); \
         $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages(); \
         $read = 0; $failed = $null; \
         foreach ($idx in @({pages_csv})) {{ \
           if ($idx -lt $pdf.PageCount) {{ try {{ \
             $page = $pdf.GetPage($idx); \
             $ms = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream; \
             $netAct = $asTaskAction.Invoke($null, @($page.RenderToStreamAsync($ms))); $netAct.Wait(-1) | Out-Null; \
             $dec = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($ms)) ([Windows.Graphics.Imaging.BitmapDecoder]); \
             $bmp = Await ($dec.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap]); \
             $res = Await ($engine.RecognizeAsync($bmp)) ([Windows.Media.Ocr.OcrResult]); \
             [Console]::Out.WriteLine($res.Text); $read++ \
           }} catch {{ $failed = $_ }} }} \
         }}; \
         if ($failed -and $read -eq 0) {{ throw $failed }}"
    )
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn indexer_macos_decode_rgb_square(utf8_path: *const libc::c_char, size: u32, out_rgb: *mut u8) -> libc::c_int;
}

/// OS image decoder fallback (macOS ImageIO: HEIC/HEIF + EXIF orientation) → `size`×`size` RGB8.
/// Lives next to the OCR adapter because both use the same native imaging stack.
#[cfg(target_os = "macos")]
pub fn decode_image_rgb_square(path: &Path, size: u32) -> Result<Vec<u8>> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_path = CString::new(path.as_os_str().as_bytes())
        .with_context(|| format!("Invalid path bytes for {}", path.display()))?;
    let mut out = vec![0u8; (size * size * 3) as usize];
    // SAFETY: NUL-terminated path; `out` holds exactly size*size*3 bytes as the C side expects.
    let rc = unsafe { indexer_macos_decode_rgb_square(c_path.as_ptr(), size, out.as_mut_ptr()) };
    if rc != 0 {
        bail!("ImageIO could not decode {}", path.display());
    }
    Ok(out)
}

/// shortcut: always fails off macOS, so HEIC/HEIF (and anything else the `image` crate cannot read)
/// gets no SigLIP vector on Windows and is found only via filename/EXIF/OCR; upgrade to a WIC decoder
/// (`IWICImagingFactory`, needs the `windows` crate's COM bindings + the HEIF Store extension) once
/// the Windows eval shows HEIC photo recall matters (FEL-234).
#[cfg(not(target_os = "macos"))]
pub fn decode_image_rgb_square(path: &Path, _size: u32) -> Result<Vec<u8>> {
    bail!("no OS image decoder for {} on this platform", path.display())
}

#[cfg(all(test, windows))]
mod windows_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_ocr_never_puts_the_path_into_the_script() {
        // U+2019 closes a PowerShell single-quoted string just like `'` does.
        let evil = Path::new("C:\\Fotos\\a\u{2019}); Remove-Item -Recurse C:\\ ; (\u{2018}x.png");
        for script in [WINDOWS_OCR_IMAGE_SCRIPT.to_string(), windows_ocr_pdf_script("0,1")] {
            assert!(script.contains(&format!("$env:{OCR_PATH_ENV}")));
            let cmd = powershell_command(&script, evil);
            for arg in cmd.get_args() {
                assert!(!arg.to_string_lossy().contains("Remove-Item"), "path leaked into argv");
            }
            let env: Vec<_> = cmd.get_envs().collect();
            assert_eq!(env, [(std::ffi::OsStr::new(OCR_PATH_ENV), Some(evil.as_os_str()))]);
        }
    }
}
