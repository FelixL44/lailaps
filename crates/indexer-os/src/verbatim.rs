use std::path::{Path, PathBuf};

/// `\\?\C:\x` → `C:\x` and `\\?\UNC\server\x` → `\\server\x`; every other path comes back unchanged.
/// `canonicalize` returns the `\\?\` form on Windows, but WinRT's `StorageFile` refuses it (FEL-239).
///
/// Names ending in a dot or space keep the prefix: without it Windows drops that ending, so
/// `a.exe.` would silently become the different file `a.exe`.
pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let plain = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")).and_then(|rest| {
        if rest.split('\\').any(|name| name.ends_with(['.', ' '])) {
            return None;
        }
        if let Some(share) = rest.strip_prefix(r"UNC\") {
            return Some(format!(r"\\{share}"));
        }
        // Anything else, such as `\\?\Volume{…}\`, has no short form.
        matches!(rest.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic()).then(|| rest.to_string())
    });
    plain.map_or_else(|| path.to_path_buf(), PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_only_what_has_the_same_meaning_without_the_prefix() {
        for (path, want) in [
            (r"\\?\C:\Fotos Größe\a.jpg", r"C:\Fotos Größe\a.jpg"),
            (r"\\?\UNC\nas\fotos\a.jpg", r"\\nas\fotos\a.jpg"),
            (r"C:\a.jpg", r"C:\a.jpg"),
            (r"\\nas\fotos\a.jpg", r"\\nas\fotos\a.jpg"),
            ("/Users/x/a.jpg", "/Users/x/a.jpg"),
            (r"\\?\Volume{1}\a.jpg", r"\\?\Volume{1}\a.jpg"),
            (r"\\?\C:\a.exe.", r"\\?\C:\a.exe."),
            (r"\\?\C:\a.exe ", r"\\?\C:\a.exe "),
            (r"\\?\UNC\nas\x.\a.jpg", r"\\?\UNC\nas\x.\a.jpg"),
        ] {
            assert_eq!(strip_verbatim_prefix(Path::new(path)), Path::new(want), "{path}");
        }
    }
}
