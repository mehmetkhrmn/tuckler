//! Bulanık arama: yazım hatalarını ve eksik harfleri tolere eder.
//!
//! Aranan metin boşluklarla kelimelere bölünür; her kelime metinde bulunmalıdır.
//! Bir kelime üç yoldan eşleşir (güçlüden zayıfa):
//! 1. metnin içinde aynen geçer ("hub" → "github"),
//! 2. metindeki bir kelimenin harfleri sırayla içinde geçer, eksik harf olabilir
//!    ("githb" → "github"),
//! 3. metindeki bir kelimeye birkaç harf uzaklıktadır: yanlış harf, fazla harf ya
//!    da yer değiştirmiş iki harf ("gihtub" → "github").
//!
//! Harf büyüklüğü ve Türkçe harfler (ı/i, ş/s, ğ/g, ü/u, ö/o, ç/c) fark etmez.

/// Bir metnin, aranan kelimelere ne kadar uyduğu. `None`: uymuyor.
/// Büyük puan daha iyi eşleşme demektir.
pub fn score(query: &str, text: &str) -> Option<u32> {
    let terms: Vec<String> = query.split_whitespace().map(fold).filter(|t| !t.is_empty()).collect();
    if terms.is_empty() {
        return None;
    }
    let hay = fold(text);
    let words: Vec<&str> = hay.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut total = 0;
    for term in &terms {
        total += term_score(term, &hay, &words)?;
    }
    Some(total)
}

fn term_score(term: &str, hay: &str, words: &[&str]) -> Option<u32> {
    if hay.contains(term) {
        return Some(3);
    }
    let len = term.chars().count();
    // Çok kısa kelimelerde bulanık eşleşme her şeyi eşleştirirdi.
    if len < 3 {
        return None;
    }
    if words.iter().any(|w| is_gapped_subsequence(term, w)) {
        return Some(2);
    }
    let allowed = if len >= 8 { 2 } else if len >= 4 { 1 } else { 0 };
    if allowed > 0 && words.iter().any(|w| within_distance(term, w, allowed)) {
        return Some(1);
    }
    None
}

/// `term`, `word`'ün içinde harfleri sırayla geçiyor mu; aradaki eksik harf en fazla iki.
fn is_gapped_subsequence(term: &str, word: &str) -> bool {
    let word_len = word.chars().count();
    let term_len = term.chars().count();
    if word_len < term_len || word_len > term_len + 2 {
        return false;
    }
    let mut it = word.chars();
    term.chars().all(|c| it.any(|w| w == c))
}

/// İki kelime arasındaki Damerau-Levenshtein uzaklığı `max` ya da daha az mı.
fn within_distance(a: &str, b: &str, max: usize) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return false;
    }
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        let mut row_min = usize::MAX;
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
            row_min = row_min.min(v);
        }
        if row_min > max {
            return false;
        }
    }
    d[n][m] <= max
}

/// Küçük harfe çevirir ve Türkçe harfleri sadeleştirir.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ı' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            '\u{307}' => '\0',
            c => c,
        })
        .filter(|&c| c != '\0')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_part_missing_letter_typo_and_swap() {
        let text = "https://github.com/tauri-apps/tauri";
        assert_eq!(score("hub", text), Some(3));
        assert_eq!(score("githb", text), Some(2));
        assert_eq!(score("gitbub", text), Some(1));
        assert_eq!(score("gihtub", text), Some(1));
        assert_eq!(score("gitlab", text), None);
    }

    #[test]
    fn every_word_must_match_and_case_and_turkish_letters_do_not_matter() {
        let text = "Toplantı Notları: Çarşamba günü İstanbul";
        assert!(score("toplanti notlari", text).is_some());
        assert!(score("CARSAMBA istanbul", text).is_some());
        assert!(score("toplantı ankara", text).is_none());
        assert!(score("   ", text).is_none());
    }

    #[test]
    fn short_words_only_match_exactly() {
        assert!(score("ab", "a big cat").is_none());
        assert!(score("cat", "a big cat").is_some());
        assert!(score("cta", "a big cat").is_none());
    }

    #[test]
    fn long_words_allow_two_mistakes() {
        assert!(score("clipbaord managr", "a clipboard manager").is_some());
        assert!(score("clpbord", "a clipboard manager").is_some());
        assert!(score("xxipboard", "a clipboard manager").is_some());
        assert!(score("xxxpboard", "a clipboard manager").is_none());
    }
}
