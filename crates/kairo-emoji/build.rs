//! Compiles the vendored Unicode data in `data/` into static tables
//! (`$OUT_DIR/data.rs`), so the picker does no parsing at runtime.
//!
//! - `emoji-test.txt` (Unicode 15.1): emoji, CLDR short names, groups, and
//!   skin-tone variants.
//! - `annotations-en.xml`, `annotations-derived-en.xml` (CLDR 45): search
//!   keywords for emoji and many symbols.
//! - `UnicodeData.txt` (Unicode 15.1): names for the symbol categories.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::{env, fs};

/// Skin tone modifiers U+1F3FB..=U+1F3FF, light to dark.
const TONES: [char; 5] = [
    '\u{1F3FB}',
    '\u{1F3FC}',
    '\u{1F3FD}',
    '\u{1F3FE}',
    '\u{1F3FF}',
];

/// Symbol categories: (variant of `Group`, code point ranges).
const SYMBOL_GROUPS: &[(&str, &[(u32, u32)])] = &[
    (
        "Arrows",
        &[
            (0x2190, 0x21FF),
            (0x27F0, 0x27FF),
            (0x2900, 0x297F),
            (0x2B00, 0x2BFF),
        ],
    ),
    (
        "Math",
        &[
            (0x00AC, 0x00AC),
            (0x00B1, 0x00B1),
            (0x00D7, 0x00D7),
            (0x00F7, 0x00F7),
            (0x2200, 0x22FF),
            (0x27C0, 0x27EF),
            (0x2980, 0x29FF),
            (0x2A00, 0x2AFF),
        ],
    ),
    (
        "Currency",
        &[
            (0x0024, 0x0024),
            (0x00A2, 0x00A5),
            (0x058F, 0x058F),
            (0x0E3F, 0x0E3F),
            (0x20A0, 0x20CF),
        ],
    ),
    ("Greek", &[(0x0391, 0x03A9), (0x03B1, 0x03C9)]),
    (
        "Punctuation",
        &[
            (0x00A1, 0x00A1),
            (0x00A6, 0x00A9),
            (0x00AB, 0x00AB),
            (0x00AE, 0x00B0),
            (0x00B6, 0x00B7),
            (0x00BB, 0x00BB),
            (0x00BF, 0x00BF),
            (0x2010, 0x205E),
        ],
    ),
    (
        "Letterlike",
        &[
            (0x00B2, 0x00B3),
            (0x00B9, 0x00B9),
            (0x00BC, 0x00BE),
            (0x2070, 0x209F),
            (0x2100, 0x218F),
        ],
    ),
    (
        "Shapes",
        &[(0x2500, 0x257F), (0x2580, 0x259F), (0x25A0, 0x25FF)],
    ),
    (
        "Technical",
        &[(0x2300, 0x23FF), (0x2600, 0x26FF), (0x2700, 0x27BF)],
    ),
];

struct Emoji {
    text: String,
    name: String,
    group: &'static str,
}

fn main() {
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("data");
    for file in [
        "emoji-test.txt",
        "annotations-en.xml",
        "annotations-derived-en.xml",
        "UnicodeData.txt",
    ] {
        println!("cargo::rerun-if-changed=data/{file}");
    }
    let read = |file: &str| fs::read_to_string(dir.join(file)).expect(file);

    let (emoji, tones) = parse_emoji_test(&read("emoji-test.txt"));
    let mut keywords = HashMap::new();
    parse_annotations(&read("annotations-en.xml"), &mut keywords);
    parse_annotations(&read("annotations-derived-en.xml"), &mut keywords);

    let mut out = String::from("pub static ENTRIES: &[Entry] = &[\n");
    let mut seen: HashSet<String> = HashSet::new();
    for e in &emoji {
        let key = strip_vs(&e.text);
        let tones = tones
            .get(&key)
            .filter(|t| t.iter().all(Option::is_some))
            .map(|t| t.iter().map(|v| v.clone().unwrap()).collect::<Vec<_>>());
        push_entry(
            &mut out,
            &e.text,
            &e.name,
            keywords.get(&key),
            e.group,
            tones.as_deref(),
        );
        seen.insert(key);
    }

    for line in read("UnicodeData.txt").lines() {
        let fields: Vec<&str> = line.split(';').collect();
        let (Ok(cp), Some(name), Some(category)) = (
            u32::from_str_radix(fields[0], 16),
            fields.get(1),
            fields.get(2),
        ) else {
            continue;
        };
        if name.starts_with('<') || category.starts_with('M') || category.starts_with('C') {
            continue;
        }
        let Some(group) = SYMBOL_GROUPS
            .iter()
            .find(|(_, ranges)| ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&cp)))
            .map(|(group, _)| *group)
        else {
            continue;
        };
        let Some(ch) = char::from_u32(cp) else {
            continue;
        };
        let text = ch.to_string();
        // Emoji already listed (e.g. ☀ ↔ ☀️) keep their emoji entry.
        if !seen.insert(text.clone()) {
            continue;
        }
        push_entry(
            &mut out,
            &text,
            &name.to_lowercase(),
            keywords.get(&text),
            group,
            None,
        );
    }
    out.push_str("];\n");

    let dest = Path::new(&env::var("OUT_DIR").unwrap()).join("data.rs");
    fs::write(dest, out).unwrap();
}

/// Fully-qualified emoji in file order, plus skin-tone variants keyed by
/// their base emoji (without variation selectors).
fn parse_emoji_test(text: &str) -> (Vec<Emoji>, HashMap<String, [Option<String>; 5]>) {
    let mut emoji = Vec::new();
    let mut tones: HashMap<String, [Option<String>; 5]> = HashMap::new();
    let mut group = None;
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("# group: ") {
            group = match name.trim() {
                "Smileys & Emotion" => Some("Smileys"),
                "People & Body" => Some("People"),
                "Animals & Nature" => Some("Animals"),
                "Food & Drink" => Some("Food"),
                "Travel & Places" => Some("Travel"),
                "Activities" => Some("Activities"),
                "Objects" => Some("Objects"),
                "Symbols" => Some("Symbols"),
                "Flags" => Some("Flags"),
                // Skin tones and hair styles on their own aren't useful picks.
                _ => None,
            };
            continue;
        }
        let Some(group) = group else { continue };
        if line.starts_with('#') || !line.contains("; fully-qualified") {
            continue;
        }
        let Some((codes, rest)) = line.split_once(';') else {
            continue;
        };
        let text: String = codes
            .split_whitespace()
            .filter_map(|c| u32::from_str_radix(c, 16).ok().and_then(char::from_u32))
            .collect();
        // "... # 😀 E1.0 grinning face"
        let Some(comment) = rest.split_once('#').map(|(_, c)| c.trim()) else {
            continue;
        };
        let name = comment
            .split_once(' ')
            .and_then(|(_, after)| after.split_once(' '))
            .map(|(_, name)| name.trim().to_owned())
            .unwrap_or_default();

        let used: Vec<usize> = text
            .chars()
            .filter_map(|c| TONES.iter().position(|&t| t == c))
            .collect();
        if used.is_empty() {
            emoji.push(Emoji { text, name, group });
            continue;
        }
        // Only one-tone variants back the tone selector; mixed-tone couples
        // would need a selector per person.
        if used.iter().all(|&t| t == used[0]) {
            let base: String = text.chars().filter(|c| !TONES.contains(c)).collect();
            tones.entry(strip_vs(&base)).or_default()[used[0]] = Some(text);
        }
    }
    (emoji, tones)
}

/// `<annotation cp="😀">face | grin | grinning face</annotation>` lines.
fn parse_annotations(xml: &str, keywords: &mut HashMap<String, Vec<String>>) {
    for line in xml.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("<annotation cp=\"") else {
            continue;
        };
        if line.contains("type=\"tts\"") {
            continue;
        }
        let Some((cp, rest)) = rest.split_once('"') else {
            continue;
        };
        let Some(body) = rest
            .strip_prefix('>')
            .and_then(|b| b.strip_suffix("</annotation>"))
        else {
            continue;
        };
        let list = keywords.entry(strip_vs(&unescape(cp))).or_default();
        for word in unescape(body).split('|') {
            let word = word.trim().to_lowercase();
            if !word.is_empty() && !list.contains(&word) {
                list.push(word);
            }
        }
    }
}

fn push_entry(
    out: &mut String,
    text: &str,
    name: &str,
    keywords: Option<&Vec<String>>,
    group: &str,
    tones: Option<&[String]>,
) {
    let name_lc = name.to_lowercase();
    let keywords: Vec<&String> = keywords
        .into_iter()
        .flatten()
        .filter(|k| **k != name_lc)
        .collect();
    let tones = match tones {
        Some(t) => format!(
            "Some([{:?}, {:?}, {:?}, {:?}, {:?}])",
            t[0], t[1], t[2], t[3], t[4]
        ),
        None => "None".to_owned(),
    };
    writeln!(
        out,
        "    Entry {{ text: {text:?}, name: {name:?}, key: {name_lc:?}, keywords: &{keywords:?}, \
         group: Group::{group}, tones: {tones} }},"
    )
    .unwrap();
}

/// Emoji are matched without U+FE0F, which CLDR and the tone variants omit.
fn strip_vs(s: &str) -> String {
    s.chars().filter(|&c| c != '\u{FE0F}').collect()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
