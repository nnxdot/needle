//! Whether lyrics a service found are for the song asked: the same title and the same artist,
//! loosely. Wrong lyrics are worse than none, so when unsure, they are not taken.
//!
//! Both names are made plain first: full-width letters as normal ones, small letters, the
//! "(feat. …)", "(Remastered …)", "- Single" style tails left out, and only letters and digits
//! kept (any script). A name in brackets counts as another name for it (NetEase writes
//! "사랑 (Love)" or keeps a translated title in brackets), except a bracket that only says what
//! kind of version it is ("Inst.", "Live", "Remix"…).

/// Words in a bracket or a tail that say what kind of version it is, not its name.
const VERSION_WORDS: [&str; 26] = [
    "feat",
    "ft",
    "featuring",
    "with",
    "prod",
    "remaster",
    "remastered",
    "version",
    "ver",
    "edit",
    "mix",
    "remix",
    "live",
    "acoustic",
    "inst",
    "instrumental",
    "radio",
    "extended",
    "single",
    "ep",
    "mono",
    "stereo",
    "deluxe",
    "bonus",
    "explicit",
    "clean",
];

/// A name with full-width forms made normal and small letters.
fn normal(text: &str) -> String {
    text.chars()
        .map(|c| match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            0x3000 => ' ',
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Only its letters and digits.
fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether a bracket or a tail says only what kind of version it is.
fn says_version(inside: &str) -> bool {
    let first = inside
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("");
    VERSION_WORDS.contains(&first)
        || inside.contains("remaster")
        || inside.contains("version")
        || inside.contains("feat.")
}

/// The name's forms to compare: the whole name without its tails, the name without its
/// brackets, and each bracket that is another name for it.
fn forms(name: &str) -> Vec<String> {
    let name = normal(name);
    // " - Single", " - EP", " - Remastered 2011" and the like.
    let mut base = name.clone();
    if let Some(cut) = base.rfind(" - ")
        && says_version(base[cut + 3..].trim())
    {
        base.truncate(cut);
    }
    // " feat. …" outside brackets.
    for tail in [" feat. ", " feat ", " ft. ", " featuring "] {
        if let Some(cut) = base.find(tail) {
            base.truncate(cut);
        }
    }
    let mut outside = String::new();
    let mut names = vec![];
    let mut rest = base.as_str();
    while let Some(start) = rest.find(['(', '[', '（', '【']) {
        let close = match rest[start..].chars().next() {
            Some('(') => ')',
            Some('[') => ']',
            Some('（') => '）',
            _ => '】',
        };
        let open_len = rest[start..].chars().next().map_or(1, char::len_utf8);
        let Some(len) = rest[start + open_len..].find(close) else {
            break;
        };
        outside.push_str(&rest[..start]);
        let inside = rest[start + open_len..start + open_len + len].trim();
        if !says_version(inside) {
            names.push(inside.to_string());
        }
        rest = &rest[start + open_len + len + close.len_utf8()..];
    }
    outside.push_str(rest);
    let mut all = vec![letters(&outside)];
    all.extend(names.iter().map(|n| letters(n)));
    all.retain(|f| !f.is_empty());
    all.dedup();
    all
}

/// Whether two titles name the same song (see the module notes).
pub fn same_title(asked: &str, found: &str) -> bool {
    let (ours, theirs) = (forms(asked), forms(found));
    ours.iter().any(|a| theirs.contains(a))
}

/// Whether two artist credits share an artist ("IVE" and "IVE (아이브)"; "A & B" and "B").
pub fn same_artist(asked: &str, found: &str) -> bool {
    let parts = |credit: &str| -> Vec<String> {
        normal(credit)
            .split([',', '&', '/', '、', ';', '×'])
            .flat_map(|p| p.split(" x ").map(str::to_string).collect::<Vec<_>>())
            .flat_map(|p| {
                p.split(" feat. ")
                    .flat_map(|q| q.split(" and "))
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .flat_map(|p| forms(&p))
            .collect()
    };
    let (ours, theirs) = (parts(asked), parts(found));
    if ours.is_empty() || theirs.is_empty() {
        return false;
    }
    ours.iter().any(|a| theirs.contains(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_match_loosely_and_never_another_song() {
        // The owner's case: another song of the same artist is never it.
        assert!(!same_title("Made My Night", "CRAZY"));
        assert!(same_title("Made My Night", "made my night"));
        assert!(same_title("Love Dive", "LOVE DIVE"));
        // Full-width forms, spaces and marks.
        assert!(same_title("ＣＲＡＺＹ", "CRAZY"));
        assert!(same_title("Hey! Hey!", "hey hey"));
        // Tails that say what kind of version it is.
        assert!(same_title("Song (feat. Someone)", "Song"));
        assert!(same_title("Song", "Song (Remastered 2011)"));
        assert!(same_title("Song - Single", "Song"));
        assert!(same_title("Song feat. Someone", "Song"));
        // A name in brackets is another name for it.
        assert!(same_title("Love", "사랑 (Love)"));
        assert!(same_title("사랑", "사랑 (Love)"));
        assert!(same_title("Kick It", "Kick It (영웅; 英雄)"));
        // A bracket that only says the kind of version is not a name.
        assert!(!same_title("Inst", "CRAZY (Inst.)"));
        // Nothing to compare: not the same.
        assert!(!same_title("", "CRAZY"));
        assert!(!same_title("!!!", "???"));
    }

    #[test]
    fn artists_match_when_one_is_in_both() {
        assert!(same_artist("LE SSERAFIM", "LE SSERAFIM"));
        assert!(same_artist("IVE", "IVE (아이브)"));
        assert!(same_artist("아이브", "IVE (아이브)"));
        assert!(same_artist("A & B", "B"));
        assert!(same_artist("Singer feat. Rapper", "Rapper, Singer"));
        assert!(!same_artist("LE SSERAFIM", "IVE"));
        assert!(!same_artist("", "IVE"));
    }
}
