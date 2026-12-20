//! かな・モーラ処理。
//!
//! 歌詞は最終的に「ひらがな + 長音符(ー)」のモーラ列として扱う。

/// 小書き文字（直前の文字と合わせて 1 モーラになるもの）
fn is_small(c: char) -> bool {
    matches!(c, 'ゃ' | 'ゅ' | 'ょ' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'ゎ')
}

pub fn is_hiragana(c: char) -> bool {
    ('\u{3041}'..='\u{3096}').contains(&c)
}

pub fn is_katakana(c: char) -> bool {
    ('\u{30A1}'..='\u{30F6}').contains(&c)
}

/// カタカナ → ひらがな（ヴ → ゔ、ー はそのまま）
pub fn kata_to_hira(s: &str) -> String {
    s.chars()
        .map(|c| {
            if is_katakana(c) {
                char::from_u32(c as u32 - 0x60).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// ひらがな → カタカナ（ー はそのまま）
pub fn hira_to_kata(s: &str) -> String {
    s.chars()
        .map(|c| {
            if is_hiragana(c) {
                char::from_u32(c as u32 + 0x60).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// 休符として扱う歌詞か
pub fn is_rest_lyric(raw: &str) -> bool {
    let t = raw.trim();
    t.is_empty()
        || matches!(
            t.to_ascii_lowercase().as_str(),
            "r" | "rest" | "pau" | "sil" | "br" | "breath" | "息" | "-r" | "rr"
        )
}

/// ローマ字 → ひらがな（よく使われる表記のみ）
fn romaji_to_hira(s: &str) -> Option<String> {
    const TABLE: &[(&str, &str)] = &[
        ("kya", "きゃ"), ("kyu", "きゅ"), ("kyo", "きょ"), ("sha", "しゃ"), ("shu", "しゅ"), ("sho", "しょ"),
        ("sya", "しゃ"), ("syu", "しゅ"), ("syo", "しょ"), ("cha", "ちゃ"), ("chu", "ちゅ"), ("cho", "ちょ"),
        ("tya", "ちゃ"), ("tyu", "ちゅ"), ("tyo", "ちょ"), ("nya", "にゃ"), ("nyu", "にゅ"), ("nyo", "にょ"),
        ("hya", "ひゃ"), ("hyu", "ひゅ"), ("hyo", "ひょ"), ("mya", "みゃ"), ("myu", "みゅ"), ("myo", "みょ"),
        ("rya", "りゃ"), ("ryu", "りゅ"), ("ryo", "りょ"), ("gya", "ぎゃ"), ("gyu", "ぎゅ"), ("gyo", "ぎょ"),
        ("bya", "びゃ"), ("byu", "びゅ"), ("byo", "びょ"), ("pya", "ぴゃ"), ("pyu", "ぴゅ"), ("pyo", "ぴょ"),
        ("ja", "じゃ"), ("ju", "じゅ"), ("jo", "じょ"), ("zya", "じゃ"), ("zyu", "じゅ"), ("zyo", "じょ"),
        ("shi", "し"), ("chi", "ち"), ("tsu", "つ"), ("ji", "じ"), ("fu", "ふ"),
        ("ka", "か"), ("ki", "き"), ("ku", "く"), ("ke", "け"), ("ko", "こ"),
        ("sa", "さ"), ("si", "し"), ("su", "す"), ("se", "せ"), ("so", "そ"),
        ("ta", "た"), ("ti", "ち"), ("tu", "つ"), ("te", "て"), ("to", "と"),
        ("na", "な"), ("ni", "に"), ("nu", "ぬ"), ("ne", "ね"), ("no", "の"),
        ("ha", "は"), ("hi", "ひ"), ("hu", "ふ"), ("he", "へ"), ("ho", "ほ"),
        ("ma", "ま"), ("mi", "み"), ("mu", "む"), ("me", "め"), ("mo", "も"),
        ("ya", "や"), ("yu", "ゆ"), ("yo", "よ"),
        ("ra", "ら"), ("ri", "り"), ("ru", "る"), ("re", "れ"), ("ro", "ろ"),
        ("la", "ら"), ("li", "り"), ("lu", "る"), ("le", "れ"), ("lo", "ろ"),
        ("wa", "わ"), ("wo", "を"),
        ("ga", "が"), ("gi", "ぎ"), ("gu", "ぐ"), ("ge", "げ"), ("go", "ご"),
        ("za", "ざ"), ("zi", "じ"), ("zu", "ず"), ("ze", "ぜ"), ("zo", "ぞ"),
        ("da", "だ"), ("di", "ぢ"), ("du", "づ"), ("de", "で"), ("do", "ど"),
        ("ba", "ば"), ("bi", "び"), ("bu", "ぶ"), ("be", "べ"), ("bo", "ぼ"),
        ("pa", "ぱ"), ("pi", "ぴ"), ("pu", "ぷ"), ("pe", "ぺ"), ("po", "ぽ"),
        ("va", "ゔぁ"), ("vi", "ゔぃ"), ("vu", "ゔ"), ("ve", "ゔぇ"), ("vo", "ゔぉ"),
        ("a", "あ"), ("i", "い"), ("u", "う"), ("e", "え"), ("o", "お"),
        ("nn", "ん"), ("n", "ん"), ("cl", "っ"),
    ];
    let lower = s.to_ascii_lowercase();
    let mut rest = lower.as_str();
    let mut out = String::new();
    'outer: while !rest.is_empty() {
        for (r, h) in TABLE {
            if rest.starts_with(r) {
                out.push_str(h);
                rest = &rest[r.len()..];
                continue 'outer;
            }
        }
        // 促音（子音重ね）
        let mut it = rest.chars();
        let c0 = it.next().unwrap();
        if let Some(c1) = it.next() {
            if c0 == c1 && "kstpgzdbhfjmrcy".contains(c0) {
                out.push('っ');
                rest = &rest[1..];
                continue;
            }
        }
        return None;
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// シーケンスファイル中の歌詞を正規化してひらがな(+ー)にする。
/// 休符なら None を返す。
pub fn normalize_lyric(raw: &str) -> Option<String> {
    let mut t = raw.trim().to_string();
    if is_rest_lyric(&t) {
        return None;
    }
    // UTAU の連続音表記 "a か" / "- か" → 末尾トークン
    if let Some(last) = t.split_whitespace().last() {
        t = last.to_string();
    }
    if is_rest_lyric(&t) {
        return None;
    }
    // 継続記号
    if matches!(t.as_str(), "-" | "+" | "~" | "～" | "〜" | "ー" | "_") {
        return Some("ー".to_string());
    }
    // ローマ字のみ
    if t.chars().all(|c| c.is_ascii_alphabetic()) {
        return romaji_to_hira(&t);
    }
    let hira = kata_to_hira(&t);
    let mut out = String::new();
    for c in hira.chars() {
        if is_hiragana(c) || c == 'ー' {
            // ゐゑ → いえ
            let c = match c {
                'ゐ' => 'い',
                'ゑ' => 'え',
                _ => c,
            };
            out.push(c);
        } else if matches!(c, '～' | '〜' | '~') {
            out.push('ー');
        }
        // それ以外（↑ 音階サフィックス、記号など）は無視
    }
    // 先頭の小書き文字は単独では発音できないので大きい文字に
    if let Some(first) = out.chars().next() {
        if is_small(first) {
            let big = match first {
                'ゃ' => 'や',
                'ゅ' => 'ゆ',
                'ょ' => 'よ',
                'ぁ' => 'あ',
                'ぃ' => 'い',
                'ぅ' => 'う',
                'ぇ' => 'え',
                'ぉ' => 'お',
                'ゎ' => 'わ',
                c => c,
            };
            out = std::iter::once(big).chain(out.chars().skip(1)).collect();
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// ひらがな(+ー)文字列をモーラに分割する。
pub fn split_moras(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in s.chars() {
        if is_small(c) {
            if let Some(last) = out.last_mut() {
                // 「っ」「ん」「ー」には付けない
                if !matches!(last.as_str(), "っ" | "ん" | "ー") {
                    last.push(c);
                    continue;
                }
            }
            out.push(c.to_string());
        } else {
            out.push(c.to_string());
        }
    }
    out
}

/// モーラの母音（a/i/u/e/o, N=ん, Q=っ, None=長音）
pub fn mora_vowel(mora: &str) -> Option<char> {
    let last = mora.chars().last()?;
    let v = match last {
        'あ' | 'か' | 'さ' | 'た' | 'な' | 'は' | 'ま' | 'や' | 'ら' | 'わ' | 'が' | 'ざ' | 'だ' | 'ば' | 'ぱ' | 'ゃ' | 'ぁ' | 'ゎ' => 'a',
        'い' | 'き' | 'し' | 'ち' | 'に' | 'ひ' | 'み' | 'り' | 'ぎ' | 'じ' | 'ぢ' | 'び' | 'ぴ' | 'ぃ' => 'i',
        'う' | 'く' | 'す' | 'つ' | 'ぬ' | 'ふ' | 'む' | 'ゆ' | 'る' | 'ぐ' | 'ず' | 'づ' | 'ぶ' | 'ぷ' | 'ゅ' | 'ぅ' | 'ゔ' => 'u',
        'え' | 'け' | 'せ' | 'て' | 'ね' | 'へ' | 'め' | 'れ' | 'げ' | 'ぜ' | 'で' | 'べ' | 'ぺ' | 'ぇ' => 'e',
        'お' | 'こ' | 'そ' | 'と' | 'の' | 'ほ' | 'も' | 'よ' | 'ろ' | 'を' | 'ご' | 'ぞ' | 'ど' | 'ぼ' | 'ぽ' | 'ょ' | 'ぉ' => 'o',
        'ん' => 'N',
        'っ' => 'Q',
        _ => return None,
    };
    Some(v)
}

/// エディタ側のモーラ表記と比較するための正規化（カタカナ、表記ゆれ吸収）
pub fn mora_key(m: &str) -> String {
    let k = hira_to_kata(m);
    k.replace('ヲ', "オ").replace('ヂ', "ジ").replace('ヅ', "ズ").replace('ヮ', "ァ")
}

/// ユーザー辞書の読みに使うカタカナ（ヲ は オ にする）
pub fn reading_kata(s: &str) -> String {
    hira_to_kata(s).replace('ヲ', "オ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize() {
        assert_eq!(normalize_lyric("a た").as_deref(), Some("た"));
        assert_eq!(normalize_lyric("- しょ").as_deref(), Some("しょ"));
        assert_eq!(normalize_lyric("R"), None);
        assert_eq!(normalize_lyric("カ↑").as_deref(), Some("か"));
        assert_eq!(normalize_lyric("ka").as_deref(), Some("か"));
        assert_eq!(normalize_lyric("-").as_deref(), Some("ー"));
        assert_eq!(normalize_lyric("きょう").as_deref(), Some("きょう"));
    }
    #[test]
    fn moras() {
        assert_eq!(split_moras("きょうっと"), vec!["きょ", "う", "っ", "と"]);
        assert_eq!(split_moras("ゔぁいおりん"), vec!["ゔぁ", "い", "お", "り", "ん"]);
        assert_eq!(mora_vowel("しゃ"), Some('a'));
        assert_eq!(mora_key("を"), "オ");
    }
}
