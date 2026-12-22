//! Two-layer Secret & Directory-Pruning Guard (PLAN.md §5 & AGENTS.md Rule 6).
//!
//! 1. **Directory Pruning:** Skips build caches, `.git`, `node_modules`, OS containers, browser
//!    profiles, and VM bundles during traversal.
//! 2. **Layer-1 Path Blocklist:** Blocks `.env*`, `.ssh/`, `.aws/`, `.gnupg/`, private key files,
//!    password databases (`.kdbx`), shell histories, and credential configs *before* `open()`.
//! 3. **Layer-2 Content Guard:** Scans extracted text with a single-pass DFA `RegexSet` + seed
//!    phrase detector *before* any index or `SQLCipher` write.

use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

use regex::RegexSet;

const PRUNED_DIR_NAMES_LOWER: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".indexer",
    "node_modules",
    "bower_components",
    ".venv",
    "venv",
    "target",
    "dist",
    "__pycache__",
    ".pytest_cache",
    ".ruff_cache",
    ".mypy_cache",
    ".next",
    ".nuxt",
    ".turbo",
    ".gradle",
    ".cargo",
    "appdata",
    "caches",
    "containers",
    "group containers",
    "saved application state",
    "deriveddata",
    "pods",
    "trash",
    ".trash",
    "$recycle.bin",
    "system volume information",
    "parallels",
    "virtualbox vms",
    ".utm",
];

const PRUNED_DIR_SUFFIXES_LOWER: &[&str] = &[
    ".vmwarevm",
    ".vbox",
    ".app",
    ".framework",
    ".bundle",
];

const PRUNED_BROWSER_SUBPATHS_LOWER: &[&str] = &[
    "google/chrome",
    "firefox/profiles",
    "bravesoftware/brave-browser",
    "microsoft/edge",
    "library/safari",
    "arc/user data",
];

const SECRET_ANCESTOR_DIRS_LOWER: &[&str] = &[
    ".ssh",
    ".aws",
    ".gnupg",
    ".kube",
    ".password-store",
    "keyrings",
];

const SECRET_EXACT_FILENAMES_LOWER: &[&str] = &[
    ".env",
    ".npmrc",
    ".pypirc",
    ".netrc",
    ".git-credentials",
    ".zsh_history",
    ".bash_history",
    ".sh_history",
    ".fish_history",
    ".psql_history",
    ".mysql_history",
    ".sqlite_history",
    ".python_history",
    ".node_repl_history",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "master.key",
    "secrets.yml",
    "secrets.yaml",
    "secrets.toml",
    "secrets.json",
];

const SECRET_EXTENSIONS_LOWER: &[&str] = &[
    "pem",
    "key",
    "p12",
    "pfx",
    "kdbx",
    "keychain",
    "keychain-db",
    "jks",
    "keystore",
    "age",
    "ovpn",
];

const SKIPPED_DISK_IMAGE_EXTENSIONS_LOWER: &[&str] = &[
    "vmdk", "vdi", "qcow2", "iso", "dmg", "pkg", "ova",
];

/// Returns `true` if `dir_path` should be completely pruned during filesystem crawling.
pub fn should_prune_directory(dir_path: &Path) -> bool {
    let Some(name) = dir_path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };

    if PRUNED_DIR_NAMES_LOWER.contains(&name.as_str()) {
        return true;
    }
    if PRUNED_DIR_SUFFIXES_LOWER.iter().any(|sfx| name.ends_with(sfx)) {
        return true;
    }
    // Inside a Photos library package only the originals are user files: resources/derivatives are
    // duplicate previews, database/, scopes/, private/ are app internals. "masters" = pre-2015 layout.
    // shortcut: originals offloaded to iCloud ("Optimize Mac Storage") are absent from originals/
    // and stay unindexed; map their resources/derivatives preview by UUID once that recall matters.
    let in_photos_library = dir_path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|p| p.to_string_lossy().to_lowercase().ends_with(".photoslibrary"));
    if in_photos_library && !matches!(name.as_str(), "originals" | "masters") {
        return true;
    }

    let full_norm = dir_path.to_string_lossy().replace('\\', "/").to_lowercase();
    if PRUNED_BROWSER_SUBPATHS_LOWER
        .iter()
        .any(|sub| full_norm.ends_with(sub) || full_norm.contains(&format!("/{sub}/")))
    {
        return true;
    }
    false
}

#[cfg(target_os = "macos")]
const ACCESS_HINT: &str = "Grant Full Disk Access to the app running the indexer (Terminal or indexer-pur): \
System Settings > Privacy & Security > Full Disk Access (Systemeinstellungen > Datenschutz & Sicherheit > \
Festplattenvollzugriff), then restart it. The Photos library needs this.";
#[cfg(not(target_os = "macos"))]
const ACCESS_HINT: &str = "Check the folder's permissions for the current user (Properties > Security).";

/// `read_dir` for the crawlers: a TCC-protected folder (Photos library, Mail, ...) fails with
/// "Operation not permitted"; warn with the fix instead of silently indexing nothing.
pub(crate) fn read_dir_or_warn(dir: &Path) -> Option<std::fs::ReadDir> {
    match std::fs::read_dir(dir) {
        Ok(rd) => Some(rd),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            tracing::warn!("no access to {}: {e}. {ACCESS_HINT}", dir.display());
            None
        }
        Err(_) => None,
    }
}

/// Returns `true` for large VM / OS installer disk images that should never be indexed.
pub fn is_excluded_binary_artifact(file_path: &Path) -> bool {
    let Some(ext) = file_path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
    else {
        return false;
    };
    SKIPPED_DISK_IMAGE_EXTENSIONS_LOWER.contains(&ext.as_str())
}

/// Layer-1 Path Secret Guard: inspects path & filename *before* opening any file bytes.
/// Returns `Some(reason)` if the file must be blocked as a secret.
pub fn classify_secret_path(file_path: &Path) -> Option<&'static str> {
    for comp in file_path.components() {
        let seg = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
        if SECRET_ANCESTOR_DIRS_LOWER.contains(&seg.as_str()) {
            return Some("secret_directory");
        }
    }

    let full_norm = file_path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    if full_norm.ends_with("/.docker/config.json") || full_norm.ends_with("/gcloud/credentials.db")
    {
        return Some("cloud_cli_credentials");
    }

    let fname = file_path
        .file_name()?
        .to_string_lossy()
        .to_ascii_lowercase();

    if fname == ".env" || fname.starts_with(".env.") {
        return Some("dotenv_secret_file");
    }
    if SECRET_EXACT_FILENAMES_LOWER.contains(&fname.as_str()) {
        return Some("sensitive_filename");
    }
    if (fname.starts_with("id_rsa_")
        || fname.starts_with("id_ed25519_")
        || fname.starts_with("id_ecdsa_"))
        && !fname.ends_with(".pub")
    {
        return Some("ssh_private_key");
    }
    if fname.contains("credentials")
        || fname.contains("client_secret")
        || (fname.contains("service_account") && fname.ends_with(".json"))
        || fname.contains("seed_phrase")
        || fname.contains("recovery_codes")
    {
        return Some("credential_filename_pattern");
    }

    if let Some(ext) = file_path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
    {
        if SECRET_EXTENSIONS_LOWER.contains(&ext.as_str()) {
            return Some("secret_key_extension");
        }
    }

    None
}

const CONTENT_SECRET_PATTERNS: &[(&str, &str)] = &[
    (
        "private_key_pem",
        r"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----",
    ),
    (
        "age_secret_key",
        r"\bAGE-SECRET-KEY-1[QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L]{58}\b",
    ),
    (
        "openai_or_anthropic_api_key",
        r"\bsk-(?:proj-|ant-api\d{2}-|live_|test_)?[A-Za-z0-9_-]{24,}\b",
    ),
    (
        "github_token",
        r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}\b|\bgithub_pat_[A-Za-z0-9_]{30,}\b",
    ),
    ("gitlab_token", r"\bglpat-[A-Za-z0-9_-]{20,}\b"),
    ("aws_access_key_id", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
    ("huggingface_token", r"\bhf_[A-Za-z0-9]{28,}\b"),
    ("linear_api_key", r"\blin_api_[A-Za-z0-9]{28,}\b"),
    ("slack_token", r"\bxox[baprs]-[0-9A-Za-z-]{24,}\b"),
    ("google_api_key", r"\bAIza[0-9A-Za-z_-]{35}\b"),
    (
        "labeled_seed_phrase",
        r"(?i)\b(?:seed\s*phrase|recovery\s*phrase|mnemonic\s*phrase|secret\s*recovery\s*words)\s*[:=-]\s*(?:[a-z]{3,8}\s+){11,23}[a-z]{3,8}\b",
    ),
];

fn content_regex_set() -> &'static RegexSet {
    static SET: OnceLock<RegexSet> = OnceLock::new();
    SET.get_or_init(|| {
        let exprs: Vec<&str> = CONTENT_SECRET_PATTERNS.iter().map(|(_, p)| *p).collect();
        RegexSet::new(exprs).expect("valid static secret regexes")
    })
}

/// Curated anchor subset of canonical English BIP-39 words used to distinguish genuine 12/24-word
/// hardware-wallet recovery lines from ordinary prose lines.
const BIP39_ANCHORS: &[&str] = &[
    "abandon", "ability", "absent", "absorb", "abstract", "absurd", "accident", "account",
    "acoustic", "acquire", "actress", "adjust", "advance", "aerobic", "affair", "afford",
    "airport", "aisle", "alcohol", "alien", "alley", "almost", "alpha", "alter", "amateur",
    "anchor", "ancient", "anger", "animal", "ankle", "antenna", "antique", "anxiety", "apology",
    "apple", "approve", "arctic", "arena", "armor", "arrow", "artefact", "asthma", "athlete",
    "atom", "auction", "audit", "autumn", "avocado", "awake", "awesome", "awkward", "bachelor",
    "bacon", "badge", "balance", "balcony", "bamboo", "banana", "bargain", "barrel", "basket",
    "battery", "beauty", "bicycle", "biology", "bitter", "blade", "blanket", "blossom", "blouse",
    "boil", "bonus", "border", "borrow", "bounce", "bracket", "breeze", "brick", "broccoli",
    "bronze", "broom", "bubble", "budget", "buffalo", "bullet", "bundle", "bunker", "burden",
    "burger", "butter", "cabbage", "cabin", "cactus", "camera", "canal", "candy", "cannon",
    "canoe", "canvas", "canyon", "captain", "carbon", "cargo", "carpet", "casino", "castle",
    "catalog", "cattle", "caution", "ceiling", "celery", "cement", "census", "cereal", "chalk",
    "chaos", " cherry", "chimney", "chronic", "chuckle", "cigar", "cinnamon", "citizen", "clarify",
    "clever", "cliff", "clinic", "clock", "cloud", "cluster", "clutch", "coconut", "coffee",
    "collect", "column", "comfort", "concert", "confirm", "connect", "control", "copper", "coral",
    "cotton", "coyote", "cradle", "crater", "cricket", " crisp", "crouch", "cruise", "crumble",
    "crystal", "culture", "curious", "curtain", "cushion", "damage", "danger", "daughter",
    "debris", "decade", "december", "decorate", "defense", "deliver", "dentist", "deposit",
    "desert", "despair", "destroy", "detect", "develop", "device", "diagram", "diamond", "diesel",
    "dignity", "dilemma", "dinosaur", "discover", "disease", "dismiss", "disorder", "display",
    "distance", "divorce", "dolphin", "donate", "donkey", "double", "dragon", "drastic", "drift",
    "dynamic", "eagle", "ecology", "economy", "educate", "electric", "elegant", "elephant",
    "elevator", "embark", "embrace", "emerald", "emotion", "empower", "endless", "endorse",
    "energy", "enforce", "engine", "enhance", "enlist", "enrich", "envelope", "episode", "erosion",
    "erupt", "escape", "essence", "eternal", "evidence", "evolve", "example", "exchange",
    "exhaust", "exhibit", "exotic", "expand", "expire", "explain", "expose", "eyebrow", "fabric",
    "faculty", "fantasy", "fashion", "fatigue", "favorite", "feather", "february", "festival",
    "fiction", "filter", "finger", "fiscal", "fitness", "flavor", "flight", "flower", "forest",
    "fortune", "fossil", "fragile", "frequent", "fringe", "frozen", "furnace", "future", "gadget",
    "galaxy", "gallery", "garage", "garbage", "garden", "garlic", "garment", "gather", "general",
    "genius", "gentle", "genuine", "gesture", "giraffe", "glance", "glimpse", "glory", "goddess",
    "gorilla", "gospel", "govern", "gravity", "grocery", "guitar", "hamster", "harbor", "harvest",
    "hazard", "hedgehog", "helmet", "history", "holiday", "hollow", "horror", "hospital", "humble",
    "hundred", "hungry", "hurdle", "husband", "hybrid", "ignore", "illegal", "illness", "imitate",
    "immense", "immune", "impact", "improve", "impulse", "include", "income", "index", "indoor",
    "industry", "infant", "inform", "inhale", "inherit", "initial", "inject", "injury", "innocent",
    "inquiry", "insane", "insect", "inspire", "install", "intact", "invest", "invite", "island",
    "isolate", "ivory", "jacket", "jaguar", "jealous", "jewel", "journey", "jungle", "junior",
    "kangaroo", "ketchup", "kidney", "kingdom", "kitchen", "kitten", "ladder", "language",
    "laptop", "laundry", "lawsuit", "leader", "lecture", "legend", "leisure", "lemon", "leopard",
    "liberty", "library", "license", "liquid", "lizard", "lobster", "lonely", "lottery", "lounge",
    "luggage", "lumber", "luxury", "lyrics", "machine", "magnet", "mammal", "manage", "mandate",
    "mansion", "manual", "marble", "margin", "marine", "market", "marriage", "master", "matrix",
    "maximum", "meadow", "measure", "mechanic", "melody", "member", "memory", "mention", "mercy",
    "message", "method", "midnight", "million", "minimum", "miracle", "mirror", "misery",
    "mistake", "mixture", "mobile", "modify", "moment", "monitor", "monkey", "monster", "morning",
    "mosquito", "mother", "motion", "mountain", "muffin", "multiply", "muscle", "museum",
    "mushroom", "mutual", "mystery", "napkin", "narrow", "nation", "nature", "negative", "neglect",
    "nephew", "network", "neutral", "nominee", "noodle", "normal", "notable", "nothing", "nuclear",
    "number", "object", "oblige", "obscure", "observe", "obtain", "obvious", "ocean", "october",
    "olive", "olympic", "onion", "online", "opinion", "option", "orange", "orbit", "orchard",
    "ordinary", "original", "orphan", "ostrich", "outdoor", "outside", "oxygen", "oyster", "ozone",
    "paddle", "palace", "panda", "panel", "panic", "panther", "paper", "parade", "parent",
    "parrot", "patient", "patrol", "pattern", "payment", "peanut", "peasant", "pelican", "penalty",
    "pencil", "people", "pepper", "perfect", "permit", "person", "phrase", "physical", "picture",
    "pioneer", "pistol", "planet", "plastic", "plunge", "poetry", "popular", "portion", "position",
    "poverty", "powder", "practice", "predict", "prepare", "present", "prevent", "primary",
    "private", "problem", "process", "produce", "profit", "program", "project", "promote",
    "protect", "provide", "public", "pudding", "pumpkin", "purchase", "purpose", "puzzle",
    "pyramid", "quality", "quantum", "quarter", "question", "rabbit", "raccoon", "radar", "railway",
    "rainbow", "random", "rebuild", "receive", "recipe", "record", "recycle", "reduce", "reflect",
    "reform", "refuse", "region", "regret", "regular", "reject", "relax", "release", "relief",
    "remedy", "remind", "remove", "render", "renew", "repair", "repeat", "replace", "report",
    "require", "rescue", "resemble", "resist", "resource", "response", "result", "retire",
    "retreat", "return", " reunite", "reveal", "review", "reward", "rhythm", "ribbon", "rifle",
    "ripple", "ritual", "rocket", "romance", "rookie", "rotate", "rough", "saddle", "safari",
    "salad", "salmon", "salute", "sample", "satisfy", "satoshi", "sauce", "sausage", "scatter",
    "scheme", "school", "science", "scissors", "scorpion", "script", "search", "season", "second",
    "secret", "section", "security", "segment", "select", "seminar", "senior", "sentence",
    "series", "service", "session", "settle", "shadow", "sheriff", "shield", "shiver", "shoulder",
    "shrimp", "shuffle", "sibling", "siege", "silent", "silver", "similar", "simple", "sister",
    "situate", "sketch", "slogan", "slush", "smooth", "social", "soldier", "solution", "someone",
    "spatial", "special", "sphere", "spider", "spirit", "sponsor", "stadium", "stamp", "stereo",
    "stomach", "strategy", "street", "struggle", "student", "subject", "submit", "subway",
    "success", "sudden", "suffer", "suggest", "summer", "sunset", "supreme", "surface", "surge",
    "surprise", "surround", "survey", "suspect", "sustain", "swallow", "symptom", "syrup",
    "system", "table", "tackle", "talent", "target", "tattoo", "tenant", "tennis", "theory",
    "thermal", "thunder", "ticket", "timber", "tissue", "tobacco", "toilet", "tomato", "tomorrow",
    "tongue", "tornado", "tourist", "traffic", "tragic", "transfer", "travel", "trigger", "trophy",
    "trouble", "trumpet", "tunnel", "turkey", "turtle", "twelve", "twenty", "typical", "umbrella",
    "unable", "unaware", "uncover", "unfair", "unfold", "unhappy", "uniform", "unique", "universe",
    "unknown", "unlock", "unusual", "upgrade", "uphold", "utility", "vacant", "vacuum", "valley",
    "vanish", "vapor", "various", "vehicle", "velvet", "vendor", "venture", "verify", "version",
    "vessel", "veteran", "viable", "vibrant", "vicious", "victory", "village", "vintage", "violin",
    "virtual", "virus", "visitor", "visual", "vital", "vivid", "volcano", "volume", "voyage",
    "walnut", "warfare", "warrior", "wealth", "weapon", "weather", "wedding", "weekend", "welcome",
    "western", "whisper", "window", "winner", "winter", "wisdom", "witness", "wonder", "world",
    " wrestle", "yellow", "zebra", "zero", "zone",
];

fn bip39_anchor_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| BIP39_ANCHORS.iter().map(|s| s.trim()).collect())
}

/// Layer-2 Content Secret Guard: checks extracted document text *before* any index or DB write.
pub fn scan_text_for_secrets(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        return None;
    }
    let matches = content_regex_set().matches(text);
    if let Some(first_idx) = matches.into_iter().next() {
        return Some(CONTENT_SECRET_PATTERNS[first_idx].0);
    }
    if detect_unlabeled_bip39_seed_line(text) {
        return Some("bip39_seed_phrase");
    }
    None
}

fn detect_unlabeled_bip39_seed_line(text: &str) -> bool {
    let anchors = bip39_anchor_set();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.len() < 45 || trimmed.len() > 260 {
            continue;
        }
        // Strip optional numbering like "1. abandon 2. ability ..."
        let words: Vec<&str> = trimmed
            .split_whitespace()
            .filter(|tok| {
                let stripped = tok.trim_end_matches(['.', ')']);
                !( !stripped.is_empty() && stripped.chars().all(|c| c.is_ascii_digit()) )
            })
            .collect();

        if !matches!(words.len(), 12 | 15 | 18 | 21 | 24) {
            continue;
        }
        // Every word in a BIP-39 phrase is strictly 3..=8 lowercase ASCII letters (no punctuation/caps).
        if !words
            .iter()
            .all(|w| (3..=8).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_lowercase()))
        {
            continue;
        }
        let anchor_hits = words.iter().filter(|w| anchors.contains(**w)).count();
        let threshold = if words.len() >= 18 { 8 } else { 6 };
        if anchor_hits >= threshold {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn prunes_dev_and_system_dirs_and_blocks_secret_paths() {
        assert!(should_prune_directory(Path::new("/Users/me/proj/node_modules")));
        assert!(should_prune_directory(Path::new("/Users/me/Library/Caches")));
        assert!(should_prune_directory(Path::new("/Users/me/VMs/Ubuntu.vmwarevm")));
        assert!(!should_prune_directory(Path::new("/Users/me/Documents/Uni_Ausland")));
        let lib = Path::new("/Users/me/Pictures/Photos Library.photoslibrary");
        assert!(!should_prune_directory(lib));
        assert!(!should_prune_directory(&lib.join("originals")));
        assert!(!should_prune_directory(&lib.join("originals/A")));
        assert!(should_prune_directory(&lib.join("resources")));
        assert!(should_prune_directory(&lib.join("database")));
        assert!(!should_prune_directory(Path::new("/Users/me/Pictures/resources")));

        assert_eq!(
            classify_secret_path(Path::new("/Users/me/proj/.env.production")),
            Some("dotenv_secret_file")
        );
        assert_eq!(
            classify_secret_path(Path::new("/Users/me/.ssh/config")),
            Some("secret_directory")
        );
        assert_eq!(
            classify_secret_path(Path::new("/Users/me/Downloads/server_prod.pem")),
            Some("secret_key_extension")
        );
        assert_eq!(
            classify_secret_path(Path::new("/Users/me/.zsh_history")),
            Some("sensitive_filename")
        );
        assert_eq!(
            classify_secret_path(Path::new("/Users/me/Documents/Steuerbescheid_2024.pdf")),
            None
        );
    }

    #[test]
    fn detects_private_keys_api_tokens_and_seed_phrases_without_false_positives() {
        assert_eq!(
            scan_text_for_secrets("note: -----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaA=="),
            Some("private_key_pem")
        );
        assert_eq!(
            scan_text_for_secrets("OPENAI_API_KEY=sk-proj-AbCdEfGhIjKlMnOpQrStUvWxYz123456"),
            Some("openai_or_anthropic_api_key")
        );
        assert_eq!(
            scan_text_for_secrets("deploy token ghp_1234567890abcdefghijklmnopqrstuvwx"),
            Some("github_token")
        );
        assert_eq!(
            scan_text_for_secrets("aws_key = AKIAIOSFODNN7EXAMPLE"),
            Some("aws_access_key_id")
        );
        assert_eq!(
            scan_text_for_secrets(
                "abandon ability absent absorb abstract absurd accident account acoustic acquire actress adjust"
            ),
            Some("bip39_seed_phrase")
        );

        // Normal multilingual documents must NOT trigger false positives
        let normal = "UNIVERSIDAD DE GUADALAJARA - Constancia oficial de estudios 2024-B.\n\
                      Einkommensteuerbescheid 2024 Finanzamt München Erstattung 642,10 EUR.";
        assert_eq!(scan_text_for_secrets(normal), None);
    }
}
