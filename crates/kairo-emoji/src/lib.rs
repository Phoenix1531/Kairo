//! Emoji and symbol data for Kairo's picker, compiled from Unicode 15.1 and
//! CLDR 45 at build time (see `build.rs`), plus search over it.

/// One pickable emoji or symbol.
#[derive(Debug)]
pub struct Entry {
    pub text: &'static str,
    /// CLDR short name for emoji, lowercased Unicode name for symbols.
    pub name: &'static str,
    /// `name` lowercased, for matching.
    pub key: &'static str,
    /// CLDR search keywords, lowercase, excluding the name itself.
    pub keywords: &'static [&'static str],
    pub group: Group,
    /// Variants for skin tones 1–5 (light to dark), when the emoji has them.
    pub tones: Option<[&'static str; 5]>,
}

impl Entry {
    /// The text to insert for skin tone `tone` (0 = default yellow).
    pub fn with_tone(&self, tone: u8) -> &'static str {
        match (self.tones, tone) {
            (Some(tones), 1..=5) => tones[usize::from(tone) - 1],
            _ => self.text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Smileys,
    People,
    Animals,
    Food,
    Travel,
    Activities,
    Objects,
    Symbols,
    Flags,
    Arrows,
    Math,
    Currency,
    Greek,
    Punctuation,
    Letterlike,
    Shapes,
    Technical,
}

impl Group {
    pub const ALL: [Group; 17] = [
        Group::Smileys,
        Group::People,
        Group::Animals,
        Group::Food,
        Group::Travel,
        Group::Activities,
        Group::Objects,
        Group::Symbols,
        Group::Flags,
        Group::Arrows,
        Group::Math,
        Group::Currency,
        Group::Greek,
        Group::Punctuation,
        Group::Letterlike,
        Group::Shapes,
        Group::Technical,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Group::Smileys => "Smileys & Emotion",
            Group::People => "People & Body",
            Group::Animals => "Animals & Nature",
            Group::Food => "Food & Drink",
            Group::Travel => "Travel & Places",
            Group::Activities => "Activities",
            Group::Objects => "Objects",
            Group::Symbols => "Signs & Symbols",
            Group::Flags => "Flags",
            Group::Arrows => "Arrows",
            Group::Math => "Math",
            Group::Currency => "Currency",
            Group::Greek => "Greek Letters",
            Group::Punctuation => "Punctuation",
            Group::Letterlike => "Letterlike & Numbers",
            Group::Shapes => "Shapes & Box Drawing",
            Group::Technical => "Technical & Dingbats",
        }
    }

    /// A character that stands for the group on its tab.
    pub fn glyph(self) -> &'static str {
        match self {
            Group::Smileys => "😀",
            Group::People => "👋",
            Group::Animals => "🐻",
            Group::Food => "🍔",
            Group::Travel => "🚗",
            Group::Activities => "⚽",
            Group::Objects => "💡",
            Group::Symbols => "💟",
            Group::Flags => "🏁",
            Group::Arrows => "→",
            Group::Math => "∑",
            Group::Currency => "€",
            Group::Greek => "Ω",
            Group::Punctuation => "§",
            Group::Letterlike => "™",
            Group::Shapes => "▦",
            Group::Technical => "⌘",
        }
    }

    /// Emoji groups render in color; the rest are text symbols.
    pub fn is_emoji(self) -> bool {
        (self as usize) <= Group::Flags as usize
    }
}

include!(concat!(env!("OUT_DIR"), "/data.rs"));

/// Every entry in `group`, in Unicode order.
pub fn group(group: Group) -> impl Iterator<Item = &'static Entry> {
    ENTRIES.iter().filter(move |e| e.group == group)
}

/// Looks an entry up by its text (any skin tone).
pub fn find(text: &str) -> Option<&'static Entry> {
    ENTRIES
        .iter()
        .find(|e| e.text == text || e.tones.is_some_and(|t| t.contains(&text)))
}

/// Entries matching every word of `query`, best first. `boost` adds a
/// per-entry bonus (e.g. how often it was used) that breaks ties.
pub fn search(query: &str, boost: impl Fn(&Entry) -> u32) -> Vec<&'static Entry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut hits: Vec<(u32, usize)> = ENTRIES
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let score = if entry.text == query || entry.with_tone(0) == query {
                1000
            } else {
                score(entry, &query, &terms)?
            };
            Some((score + boost(entry), index))
        })
        .collect();
    // Higher score first; Unicode order (emoji before symbols) breaks ties.
    hits.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().map(|(_, index)| &ENTRIES[index]).collect()
}

/// Sum of the best match for each term, or `None` if any term misses.
fn score(entry: &Entry, query: &str, terms: &[&str]) -> Option<u32> {
    let mut total = 0;
    if entry.key == query {
        total += 100;
    } else if entry.key.starts_with(query) {
        total += 8;
    }
    let head = words(entry.key).last();
    for term in terms {
        let mut best = 0;
        for word in words(entry.key) {
            if word == *term {
                // The last word names the thing ("red heart" is a heart).
                best = best.max(if Some(word) == head { 46 } else { 40 });
            } else if word.starts_with(term) {
                best = best.max(20);
            }
        }
        for keyword in entry.keywords {
            if keyword == term {
                best = best.max(28);
            } else if words(keyword).any(|w| w.starts_with(term)) {
                best = best.max(12);
            }
        }
        if best == 0 && term.len() >= 3 && entry.key.contains(term) {
            best = 5;
        }
        if best == 0 {
            return None;
        }
        total += best;
    }
    // Among equal matches, shorter names are the more basic emoji
    // ("red heart" over "heart with ribbon").
    let brevity = 30u32.saturating_sub(entry.key.len() as u32) / 2;
    Some(total + brevity)
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_complete() {
        let emoji = ENTRIES.iter().filter(|e| e.group.is_emoji()).count();
        let symbols = ENTRIES.len() - emoji;
        assert!(emoji > 1800, "{emoji} emoji");
        assert!(symbols > 1500, "{symbols} symbols");
        for group in Group::ALL {
            assert!(self::group(group).next().is_some(), "{group:?} is empty");
        }
    }

    #[test]
    fn emoji_have_names_keywords_and_tones() {
        let grin = find("😀").unwrap();
        assert_eq!(grin.name, "grinning face");
        assert!(grin.keywords.contains(&"grin"));
        assert_eq!(grin.group, Group::Smileys);

        let wave = find("👋").unwrap();
        assert_eq!(wave.with_tone(0), "👋");
        assert_eq!(wave.with_tone(5), "👋🏿");
        assert_eq!(find("👋🏻").map(|e| e.text), Some("👋"));
        // Toned variants are not separate entries.
        assert!(ENTRIES.iter().all(|e| !e.text.contains('\u{1F3FB}')));
    }

    #[test]
    fn symbols_are_named_and_not_duplicated() {
        let arrow = find("→").unwrap();
        assert_eq!(arrow.name, "rightwards arrow");
        assert_eq!(arrow.group, Group::Arrows);
        assert_eq!(find("€").unwrap().group, Group::Currency);
        assert_eq!(find("α").unwrap().name, "greek small letter alpha");
        let mut texts: Vec<&str> = ENTRIES.iter().map(|e| e.text).collect();
        texts.sort_unstable();
        texts.dedup();
        assert_eq!(texts.len(), ENTRIES.len());
    }

    #[test]
    fn search_ranks_sensible_results_first() {
        let first = |q: &str| search(q, |_| 0).first().map(|e| e.text);
        assert_eq!(first("grinning face"), Some("😀"));
        assert_eq!(first("thumbs up"), Some("👍"));
        let top = |q: &str, n| {
            search(q, |_| 0)
                .into_iter()
                .take(n)
                .map(|e| e.text)
                .collect::<Vec<_>>()
        };
        assert!(top("heart", 5).contains(&"❤️"), "{:?}", top("heart", 5));
        assert_eq!(first("rightwards arrow"), Some("→"));
        assert_eq!(first("euro"), Some("€"));
        assert_eq!(first("→"), Some("→"));
        // Keywords find things their names don't mention.
        assert!(top("laugh", 5).contains(&"😂"), "{:?}", top("laugh", 5));
        assert_eq!(first("pi"), Some("π"));
        assert!(search("zzqx", |_| 0).is_empty());
        assert!(search("  ", |_| 0).is_empty());
    }

    #[test]
    #[ignore = "prints rankings for tuning"]
    fn show_rankings() {
        for q in [
            "heart", "laugh", "smile", "cat", "fire", "check", "arrow", "pi", "deg", "tm",
        ] {
            let top: Vec<_> = search(q, |_| 0)
                .into_iter()
                .take(8)
                .map(|e| e.text)
                .collect();
            println!("{q:>6}: {}", top.join(" "));
        }
    }

    #[test]
    fn boost_breaks_ties() {
        let plain = search("cat", |_| 0);
        let favourite = plain[3].text;
        let boosted = search("cat", |e| if e.text == favourite { 500 } else { 0 });
        assert_eq!(boosted[0].text, favourite);
    }

    #[test]
    fn search_is_fast() {
        let started = std::time::Instant::now();
        for q in ["s", "sm", "smi", "smil", "smile", "smiling face"] {
            search(q, |_| 0);
        }
        // Six keystrokes, well inside 16 ms each even in debug builds.
        assert!(
            started.elapsed().as_millis() < 6 * 16,
            "{:?}",
            started.elapsed()
        );
    }
}
