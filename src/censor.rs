use crate::library::{fold, Lyrics};

const LEAD: f32 = 0.18;
const TRAIL: f32 = 0.22;
const SLOWEST: f32 = 0.42;

const STARTS: [&str; 32] = [
    "fuck", "motherf", "mothaf", "muthaf", "shit", "bullshit", "horseshit", "bitch", "nigg", "cunt", "whore", "slut", "asshole", "dickhead", "faggot",
    "wank", "fasz", "kurva", "geci", "picsa", "basz", "bebasz", "kibasz", "megbasz", "elbasz", "szetbasz", "osszebasz", "atbasz", "segg", "kocsog", "ribanc",
    "buzi",
];
const WHOLE: [&str; 34] = [
    "ass", "asses", "badass", "dumbass", "dick", "dicks", "cock", "cocks", "pussy", "pussies", "hoe", "hoes", "fag", "fags", "tits", "twat", "baszd", "lebasz",
    "lebaszom", "felbasz", "felbaszott", "szar", "szart", "szarok", "szaros", "szarul", "szarni", "szarba", "fos", "fost", "pina", "pinat", "punci", "puncit",
];

pub fn own_words(text: &str) -> Vec<String> {
    text.split([',', ';', '\n']).map(|w| tidy(w.trim())).filter(|w| !w.is_empty()).collect()
}

fn tidy(word: &str) -> String {
    fold(word).trim_matches(|c: char| !c.is_alphanumeric() && c != '*').to_string()
}

fn explicit(word: &str, own: &[String]) -> bool {
    word.split(['-', '–', '—', '/']).map(tidy).any(|w| {
        let masked = w.contains('*') && w.chars().any(char::is_alphabetic);
        masked || WHOLE.contains(&w.as_str()) || STARTS.iter().any(|s| w.starts_with(s)) || own.contains(&w)
    })
}

fn syllables(word: &str) -> f32 {
    let mut before = false;
    let mut count = 0;
    for c in fold(word).chars() {
        let vowel = "aeiouy".contains(c);
        count += (vowel && !before) as u32;
        before = vowel;
    }
    count.max(1) as f32 + 0.25
}

pub fn spans(lyrics: &Lyrics, whole_line: bool, own: &[String]) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = Vec::new();
    for (i, (start, text)) in lyrics.lines.iter().enumerate() {
        let Some(start) = *start else { continue };
        let words: Vec<&str> = text.split_whitespace().collect();
        if !words.iter().any(|w| explicit(w, own)) {
            continue;
        }
        let total: f32 = words.iter().map(|w| syllables(w)).sum();
        let next = lyrics.lines[i + 1..].iter().filter_map(|l| l.0).find(|t| *t > start);
        let length = next.map_or(f32::MAX, |n| n - start).min(total * SLOWEST);
        let mut at = start;
        for word in words {
            let end = at + length * syllables(word) / total;
            if explicit(word, own) {
                let [from, to] = if whole_line { [start, start + length] } else { [at, end] };
                let (from, to) = ((from - LEAD).max(0.0), to + TRAIL);
                match out.last_mut() {
                    Some(last) if from <= last[1] => last[1] = last[1].max(to),
                    _ => out.push([from, to]),
                }
            }
            at = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(lines: &[(f32, &str)]) -> Lyrics {
        Lyrics { lines: lines.iter().map(|(t, l)| (Some(*t), l.to_string())).collect(), synced: true }
    }

    #[test]
    fn explicit_words_are_found_and_innocent_ones_are_left_alone() {
        for word in ["Fuckin'", "SHIT!", "motherfuckers", "f**k", "(bitch)", "kurva,", "Kibaszott", "szar", "picsába", "ass", "bad-ass"] {
            assert!(explicit(word, &[]), "{word}");
        }
        for word in ["class", "pass", "száraz", "szarvas", "szárny", "cocktail", "picsi", "shift", "hoewever", "*", "grass", "kocsi", "fosztó"] {
            assert!(!explicit(word, &[]), "{word}");
        }
        assert!(explicit("Pancake", &own_words("waffle, pancake")));
    }

    #[test]
    fn a_word_is_covered_where_it_is_sung() {
        let lyrics = song(&[(10.0, "one two three shit five six"), (14.0, "clean line"), (16.0, "damn fuck")]);
        let found = spans(&lyrics, false, &[]);
        assert_eq!(found.len(), 2, "{found:?}");
        let [from, to] = found[0];
        assert!((11.3..12.0).contains(&from) && (12.2..13.0).contains(&to), "{found:?}");
        assert!(found[1][0] > 16.0 && found[1][1] < 17.5, "{found:?}");
        let lines = spans(&lyrics, true, &[]);
        assert!(lines[0][0] < 10.0 && lines[0][1] > 13.0, "{lines:?}");
    }

    #[test]
    fn neighbours_join_and_plain_lyrics_are_skipped() {
        assert_eq!(spans(&song(&[(1.0, "shit shit shit")]), false, &[]).len(), 1);
        let plain = Lyrics { lines: vec![(None, "shit".into())], synced: false };
        assert!(spans(&plain, false, &[]).is_empty());
    }
}
