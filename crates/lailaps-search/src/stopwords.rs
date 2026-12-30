//! Multilingual (DE/EN/ES/PT) stopword lists, ASCII folding, and identifier/filename splitting.
//!
//! Shared across `B1` (OS-Suche Fair), `B2` (Metadata BM25), and `B3` (Fulltext Multi-Field BM25F).

use std::collections::HashSet;
use std::sync::OnceLock;

const STOPWORDS_RAW: &[&str] = &[
    // German
    "aber", "alle", "allem", "allen", "aller", "alles", "als", "also", "am", "an", "ander",
    "andere", "anderem", "anderen", "anderer", "anderes", "auch", "auf", "aus", "bei", "beim",
    "bin", "bis", "bist", "da", "damit", "dann", "das", "dass", "dazu", "dein", "deine", "dem",
    "den", "denn", "der", "deren", "des", "dessen", "dich", "die", "dies", "diese", "diesem",
    "diesen", "dieser", "dieses", "dir", "doch", "dort", "du", "durch", "ein", "eine", "einem",
    "einen", "einer", "eines", "er", "es", "euch", "euer", "eure", "fuer", "für", "gegen",
    "gewesen", "hab", "habe", "haben", "hat", "hatte", "hatten", "hier", "hin", "hinter", "ich",
    "ihm", "ihn", "ihnen", "ihr", "ihre", "ihrem", "ihren", "ihrer", "im", "in", "indem", "ins",
    "ist", "jede", "jedem", "jeden", "jeder", "jedes", "jetzt", "kann", "kein", "keine", "keinem",
    "keinen", "keiner", "können", "machen", "man", "mein", "meine", "meinem", "meinen", "meiner",
    "meines", "mich", "mir", "mit", "muss", "nach", "nicht", "nichts", "noch", "nun", "nur",
    "ob", "oder", "ohne", "sehr", "sein", "seine", "seinem", "seinen", "seiner", "selbst", "sich",
    "sie", "sind", "so", "solche", "soll", "sollen", "sondern", "sonst", "ueber", "über", "um",
    "und", "uns", "unser", "unsere", "unserem", "unseren", "unserer", "unter", "viel", "vom",
    "von", "vor", "waehrend", "während", "war", "waren", "warst", "was", "weg", "wegen", "weil",
    "weiter", "welche", "welchem", "welchen", "welcher", "welches", "wenn", "wer", "werde",
    "werden", "wie", "wieder", "will", "wir", "wird", "wirst", "wo", "wollen", "wollte", "wuerde",
    "würde", "zu", "zum", "zur", "zwischen",
    // English
    "a", "about", "above", "after", "again", "against", "all", "am", "an", "and", "any", "are",
    "as", "at", "be", "because", "been", "before", "being", "below", "between", "both", "but",
    "by", "can", "could", "did", "do", "does", "doing", "down", "during", "each", "few", "for",
    "from", "further", "had", "has", "have", "having", "he", "her", "here", "hers", "herself",
    "him", "himself", "his", "how", "i", "if", "in", "into", "is", "it", "its", "itself", "just",
    "me", "more", "most", "my", "myself", "no", "nor", "not", "now", "of", "off", "on", "once",
    "only", "or", "other", "our", "ours", "out", "over", "own", "same", "she", "should", "so",
    "some", "such", "than", "that", "the", "their", "theirs", "them", "themselves", "then",
    "there", "these", "they", "this", "those", "through", "to", "too", "under", "until", "up",
    "very", "was", "we", "were", "what", "when", "where", "which", "while", "who", "whom", "why",
    "will", "with", "would", "you", "your", "yours",
    // Spanish
    "al", "algo", "algunas", "algunos", "ante", "antes", "como", "con", "contra", "cual",
    "cuando", "de", "del", "desde", "donde", "durante", "e", "el", "ella", "ellas", "ellos",
    "en", "entre", "era", "eran", "eres", "es", "esa", "esas", "ese", "eso", "esos", "esta",
    "estaba", "estado", "estan", "estar", "estas", "este", "esto", "estos", "fue", "fueron",
    "ha", "habia", "han", "hasta", "hay", "la", "las", "le", "les", "lo", "los", "mas", "me",
    "mi", "mis", "mucho", "muy", "nada", "ni", "no", "nos", "nosotros", "nuestra", "nuestro",
    "o", "os", "otra", "otro", "para", "pero", "poco", "por", "porque", "que", "quien", "se",
    "sea", "segun", "ser", "si", "sido", "sin", "sobre", "somos", "son", "soy", "su", "sus",
    "tambien", "te", "tengo", "ti", "tiene", "tienen", "todo", "todos", "tu", "tus", "un", "una",
    "uno", "unos", "y", "ya", "yo",
    // Portuguese
    "a", "ao", "aos", "aquela", "aquele", "aquilo", "as", "ate", "com", "como", "da", "das",
    "de", "dela", "dele", "deles", "depois", "do", "dos", "e", "ela", "elas", "ele", "eles",
    "em", "entre", "era", "eram", "essa", "esse", "esta", "estao", "estar", "este", "eu", "foi",
    "for", "foram", "ha", "isso", "isto", "ja", "lhe", "lhes", "mais", "mas", "me", "mesmo",
    "meu", "meus", "minha", "muito", "na", "nao", "nas", "nem", "no", "nos", "nossa", "nosso",
    "num", "numa", "o", "os", "ou", "para", "pela", "pelas", "pelo", "pelos", "por", "qual",
    "quando", "que", "quem", "se", "sem", "ser", "seu", "seus", "so", "sobre", "somos", "sou",
    "sua", "suas", "tambem", "te", "tem", "ter", "teu", "toda", "todas", "todo", "todos", "tu",
    "tua", "um", "uma", "umas", "uns", "voce", "voces",
];

fn stopword_set() -> &'static HashSet<String> {
    static SET: OnceLock<HashSet<String>> = OnceLock::new();
    // Folded like the tokens they are compared with, else "für" (→ "fur") never matches.
    SET.get_or_init(|| STOPWORDS_RAW.iter().map(|w| ascii_fold_lowercase(w)).collect())
}

pub fn is_stopword(folded_lower_token: &str) -> bool {
    stopword_set().contains(folded_lower_token)
}

/// Folds common Latin diacritics (DE/ES/PT/FR/IT) into lowercase ASCII equivalents.
/// Preserves ASCII alphanumerics and selected punctuation as passed.
pub fn ascii_fold_lowercase(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            'ä' | 'Ä' | 'á' | 'Á' | 'à' | 'À' | 'â' | 'Â' | 'ã' | 'Ã' | 'å' | 'Å' => out.push('a'),
            'ö' | 'Ö' | 'ó' | 'Ó' | 'ò' | 'Ò' | 'ô' | 'Ô' | 'õ' | 'Õ' => out.push('o'),
            'ü' | 'Ü' | 'ú' | 'Ú' | 'ù' | 'Ù' | 'û' | 'Û' => out.push('u'),
            'é' | 'É' | 'è' | 'È' | 'ê' | 'Ê' | 'ë' | 'Ë' => out.push('e'),
            'í' | 'Í' | 'ì' | 'Ì' | 'î' | 'Î' | 'ï' | 'Ï' => out.push('i'),
            'ñ' | 'Ñ' => out.push('n'),
            'ç' | 'Ç' => out.push('c'),
            'ß' => out.push_str("ss"),
            'ý' | 'Ý' | 'ÿ' => out.push('y'),
            c => {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

/// Splits a filename, path, or code symbol on delimiters AND CamelCase boundaries,
/// returning lowercase ASCII-folded tokens (without stripping stopwords).
pub fn split_identifier_and_ascii_fold(input: &str) -> Vec<String> {
    let mut raw_parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut prev_was_lower = false;
    let mut prev_was_alpha = false;
    let mut prev_was_digit = false;

    for ch in input.chars() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                raw_parts.push(std::mem::take(&mut current));
            }
            prev_was_lower = false;
            prev_was_alpha = false;
            prev_was_digit = false;
            continue;
        }

        let is_upper = ch.is_uppercase();
        let is_digit = ch.is_ascii_digit();
        let is_alpha = ch.is_alphabetic();

        let split_camel = prev_was_lower && is_upper;
        let split_alpha_digit = (prev_was_alpha && is_digit) || (prev_was_digit && is_alpha);
        if (split_camel || split_alpha_digit) && !current.is_empty() {
            raw_parts.push(std::mem::take(&mut current));
        }

        current.push(ch);
        prev_was_lower = ch.is_lowercase();
        prev_was_alpha = is_alpha;
        prev_was_digit = is_digit;
    }
    if !current.is_empty() {
        raw_parts.push(current);
    }

    raw_parts
        .into_iter()
        .map(|p| ascii_fold_lowercase(&p))
        .filter(|p| !p.is_empty())
        .collect()
}

/// Cleans a natural-language or navigational query for `B1` (OS-Suche Fair):
/// preserves exact identifier/filename tokens (e.g. `package.json`, `INV-2024-88412`) while
/// stripping DE/EN/ES/PT stopwords and punctuation.
pub fn clean_query_tokens(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in query.split_whitespace() {
        let trimmed = raw.trim_matches(|c: char| {
            !c.is_alphanumeric() && c != '_' && c != '.' && c != '-'
        });
        if trimmed.is_empty() {
            continue;
        }
        let folded = ascii_fold_lowercase(trimmed);
        // Always keep filename-like / code-like tokens with `.`, `_`, `-` or digits intact.
        let looks_identifier = trimmed.contains('.')
            || trimmed.contains('_')
            || trimmed.contains('-')
            || trimmed.chars().any(|c| c.is_ascii_digit());

        if looks_identifier {
            if !out.iter().any(|x| x == trimmed) {
                out.push(trimmed.to_string());
            }
            continue;
        }

        if folded.len() >= 2 && !is_stopword(&folded) {
            if !out.iter().any(|x: &String| ascii_fold_lowercase(x) == folded) {
                out.push(trimmed.to_string());
            }
        }
    }

    // Fallback: if all words were stopwords, keep original non-empty words.
    if out.is_empty() {
        for raw in query.split_whitespace() {
            let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric());
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_multilingual_diacritics_and_splits_camel_case() {
        assert_eq!(ascii_fold_lowercase("Cancún München São Paulo"), "cancun munchen sao paulo");
        assert_eq!(
            split_identifier_and_ascii_fold("useQuickLookPreview_2026.ts"),
            vec!["use", "quick", "look", "preview", "2026", "ts"]
        );
    }

    #[test]
    fn cleans_de_en_es_pt_stopwords_while_preserving_identifiers() {
        let de = clean_query_tokens("Studienbescheinigung von der Universität in Mexiko");
        assert_eq!(de, vec!["Studienbescheinigung", "Universität", "Mexiko"]);
        assert_eq!(clean_query_tokens("Mietvertrag für die Wohnung über Lissabon"), vec!["Mietvertrag", "Wohnung", "Lissabon"]);

        let nav = clean_query_tokens("fn calibrate_cross_modal_logits");
        assert!(nav.contains(&"calibrate_cross_modal_logits".to_string()));

        let inv = clean_query_tokens("INV-2024-88412");
        assert_eq!(inv, vec!["INV-2024-88412"]);
    }
}
