use crate::models::{
    CharDetail, CharDetailEntry, CharHint, Heteronym, LocalLookup, LocalTerm, UnihanInfo,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;

pub const MOE_SOURCE: &str = "教育部《重編國語辭典修訂本》";
pub const UNIHAN_SOURCE: &str = "Unihan";

pub fn is_han(c: char) -> bool {
    matches!(
        c as u32,
        0x3007 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF
    )
}

pub fn han_chars(text: &str) -> Vec<char> {
    text.chars().filter(|c| is_han(*c)).collect()
}

fn variant_chars(conn: &Connection, ch: &str) -> Vec<String> {
    let mut stmt = match conn.prepare("SELECT traditional FROM variants WHERE simplified = ?1") {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let rows = stmt.query_map(params![ch], |row| row.get::<_, String>(0));
    match rows {
        Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
        Err(_) => Vec::new(),
    }
}

fn moe_readings(conn: &Connection, ch: &str) -> Option<Vec<Heteronym>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT readings FROM chars WHERE char = ?1",
            params![ch],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    raw.and_then(|s| serde_json::from_str::<Vec<Heteronym>>(&s).ok())
}

fn unihan_row(conn: &Connection, ch: &str) -> Option<UnihanInfo> {
    conn.query_row(
        "SELECT pinyin, definition FROM unihan WHERE char = ?1",
        params![ch],
        |row| {
            let py: String = row.get(0)?;
            let def: String = row.get(1).unwrap_or_default();
            Ok((py, def))
        },
    )
    .optional()
    .ok()
    .flatten()
    .map(|(py, def)| UnihanInfo {
        pinyin: serde_json::from_str(&py).unwrap_or_default(),
        definition: def,
    })
}

fn push_unique(target: &mut Vec<String>, value: &str) {
    let value = value.trim();
    if !value.is_empty() && !target.iter().any(|x| x == value) {
        target.push(value.to_string());
    }
}

fn hint_for_char(conn: &Connection, ch: char) -> CharHint {
    let chs = ch.to_string();
    let mut readings: Vec<String> = Vec::new();
    let mut source = String::new();
    let mut traditional: Option<String> = None;
    let mut saw_moe = false;

    // Direct MOE entry (traditional characters usually hit here).
    if let Some(hets) = moe_readings(conn, &chs) {
        saw_moe = true;
        for h in &hets {
            for token in h.pinyin.split_whitespace() {
                push_unique(&mut readings, token);
            }
        }
    }

    // Simplified -> traditional variants.
    let variants = variant_chars(conn, &chs);
    for v in &variants {
        if let Some(hets) = moe_readings(conn, v) {
            if traditional.is_none() {
                traditional = Some(v.clone());
            }
            saw_moe = true;
            for h in &hets {
                for token in h.pinyin.split_whitespace() {
                    push_unique(&mut readings, token);
                }
            }
        }
    }
    if saw_moe {
        source = MOE_SOURCE.to_string();
    }

    // Unihan readings are the fallback for characters the MOE dictionary does not cover.
    // (Mixing in Unihan's archaic extras for common characters makes the ambiguity hints noisy.)
    if !saw_moe {
        let mut lookup_chars = vec![chs.clone()];
        lookup_chars.extend(variants.iter().cloned());
        for c in &lookup_chars {
            if let Some(info) = unihan_row(conn, c) {
                for p in info.pinyin {
                    if p.chars().any(|k| !k.is_ascii()) {
                        push_unique(&mut readings, &p);
                    }
                }
            }
        }
        if !readings.is_empty() {
            source = UNIHAN_SOURCE.to_string();
        }
    }
    let primary = readings.first().cloned().unwrap_or_default();
    CharHint {
        char: chs,
        readings,
        primary,
        source,
        traditional,
    }
}

fn char_entry_term(conn: &Connection, ch: char) -> Option<LocalTerm> {
    let hint = hint_for_char(conn, ch);
    let mut entry_char = hint.char.clone();
    if moe_readings(conn, &entry_char).is_none() {
        if let Some(t) = hint.traditional.clone() {
            entry_char = t;
        }
    }
    let hets = moe_readings(conn, &entry_char)?;
    let first = hets.first()?;
    let defs: Vec<_> = first.definitions.iter().take(3).cloned().collect();
    let meaning = defs
        .iter()
        .take(2)
        .map(|d| d.def.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("；");
    Some(LocalTerm {
        term: hint.char.clone(),
        pinyin: if first.pinyin.is_empty() {
            hint.primary.clone()
        } else {
            first.pinyin.clone()
        },
        meaning,
        definitions: defs,
        source: MOE_SOURCE.to_string(),
    })
}

fn variant_word_candidates(conn: &Connection, term: &str) -> Vec<String> {
    let mut candidates = vec![String::new()];
    for ch in term.chars() {
        let chs = ch.to_string();
        let vars = variant_chars(conn, &chs);
        let mut opts = vec![chs];
        opts.extend(vars);
        let mut next = Vec::new();
        for prefix in &candidates {
            for opt in &opts {
                next.push(format!("{prefix}{opt}"));
                if next.len() >= 64 {
                    break;
                }
            }
            if next.len() >= 64 {
                break;
            }
        }
        candidates = next;
    }
    candidates
}

/// Look up a word in MOE, trying exact form and simplified->traditional variants.
fn lookup_word_row(conn: &Connection, term: &str) -> Option<(String, Vec<Heteronym>)> {
    for cand in variant_word_candidates(conn, term) {
        let raw: Option<String> = conn
            .query_row(
                "SELECT readings FROM words WHERE term = ?1",
                params![cand],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten();
        if let Some(raw) = raw {
            if let Ok(hets) = serde_json::from_str::<Vec<Heteronym>>(&raw) {
                if !hets.is_empty() {
                    return Some((cand, hets));
                }
            }
        }
    }
    None
}

fn word_term(original: &str, _matched: &str, hets: &[Heteronym]) -> LocalTerm {
    let first = &hets[0];
    let defs: Vec<_> = first.definitions.iter().take(4).cloned().collect();
    let meaning = defs
        .iter()
        .take(2)
        .map(|d| d.def.trim().trim_end_matches('。').to_string())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("；");
    LocalTerm {
        term: original.to_string(),
        pinyin: first.pinyin.clone(),
        meaning,
        definitions: defs,
        source: MOE_SOURCE.to_string(),
    }
}

pub fn lookup_char_detail(conn: &Connection, ch: &str) -> CharDetail {
    let mut entries = Vec::new();
    let mut seen_chars = HashSet::new();
    let mut add_moe = |matched: &str| {
        if entries.len() >= 4 || seen_chars.contains(matched) {
            return;
        }
        if let Some(hets) = moe_readings(conn, matched) {
            seen_chars.insert(matched.to_string());
            entries.push(CharDetailEntry {
                matched_char: matched.to_string(),
                source: MOE_SOURCE.to_string(),
                heteronyms: hets,
            });
        }
    };

    add_moe(ch);
    let variants = variant_chars(conn, ch);
    for v in &variants {
        add_moe(v);
    }

    let mut unihan = unihan_row(conn, ch);
    if unihan.is_none() {
        for v in &variants {
            if let Some(info) = unihan_row(conn, v) {
                unihan = Some(info);
                break;
            }
        }
    }
    if let Some(ref u) = unihan {
        if u.definition.is_empty() && u.pinyin.is_empty() {
            unihan = None;
        }
    }

    CharDetail {
        char: ch.to_string(),
        entries,
        unihan,
    }
}

pub fn local_lookup(conn: &Connection, text: &str) -> LocalLookup {
    let han = han_chars(text);
    let char_hints: Vec<CharHint> = han.iter().map(|c| hint_for_char(conn, *c)).collect();
    let mut terms: Vec<LocalTerm> = Vec::new();
    let mut seen_terms: HashSet<String> = HashSet::new();

    let mut push_term = |terms: &mut Vec<LocalTerm>, term: LocalTerm| {
        if terms.len() >= 10 {
            return;
        }
        if term.term.is_empty() || term.meaning.is_empty() || seen_terms.contains(&term.term) {
            return;
        }
        seen_terms.insert(term.term.clone());
        terms.push(term);
    };

    // Exact word lookup for short selections (e.g. the user selected a whole word).
    let all_han: String = han.iter().collect();
    if (2..=12).contains(&all_han.chars().count()) && han.len() == text.chars().filter(|c| !c.is_whitespace()).count()
    {
        if let Some((matched, hets)) = lookup_word_row(conn, &all_han) {
            push_term(&mut terms, word_term(&all_han, &matched, &hets));
        }
    }

    // Greedy longest-match over contiguous Han runs.
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !is_han(chars[i]) {
            i += 1;
            continue;
        }
        let start_run = i;
        while i < chars.len() && is_han(chars[i]) {
            i += 1;
        }
        if terms.len() >= 10 {
            break;
        }
        let run = &chars[start_run..i];
        if run.len() < 2 {
            continue;
        }
        let mut p = 0;
        while p < run.len() && terms.len() < 10 {
            let mut matched_now = false;
            let max_len = (run.len() - p).min(8);
            let mut l = max_len;
            while l >= 2 {
                let sub: String = run[p..p + l].iter().collect();
                if let Some((_m, hets)) = lookup_word_row(conn, &sub) {
                    push_term(&mut terms, word_term(&sub, &sub, &hets));
                    p += l;
                    matched_now = true;
                    break;
                }
                l -= 1;
            }
            if !matched_now {
                p += 1;
            }
        }
    }

    // Single-character selection: include its dictionary entry as a term.
    if han.len() == 1 && terms.is_empty() {
        if let Some(t) = char_entry_term(conn, han[0]) {
            push_term(&mut terms, t);
        }
    }

    LocalLookup {
        text: text.to_string(),
        char_hints,
        terms,
    }
}

pub fn prompt_reference(local: &LocalLookup) -> String {
    let mut out = String::new();
    out.push_str("【原文逐字索引与本地词典候选读音】\n");
    for (idx, hint) in local.char_hints.iter().enumerate() {
        let readings = if hint.readings.is_empty() {
            "本地词典未收".to_string()
        } else {
            hint.readings.join(" / ")
        };
        out.push_str(&format!("{}. {} → {}\n", idx + 1, hint.char, readings));
    }
    if !local.terms.is_empty() {
        out.push_str("\n【本地词典参考词条（可能与当前句语境不合，仅供参考）】\n");
        for t in local.terms.iter().take(8) {
            let py = if t.pinyin.is_empty() {
                String::new()
            } else {
                format!("（{}）", t.pinyin)
            };
            out.push_str(&format!("- {}{}：{}\n", t.term, py, t.meaning));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_test_db() -> Connection {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/resources/dict.sqlite");
        Connection::open(path).expect("bundled dictionary")
    }

    #[test]
    fn simplified_context_readings() {
        let conn = open_test_db();
        let local = local_lookup(&conn, "学而时习之，不亦说乎？");
        assert_eq!(local.char_hints.len(), 9);
        let shuo = local.char_hints.iter().find(|h| h.char == "说").unwrap();
        assert!(shuo.readings.contains(&"yuè".to_string()), "readings: {:?}", shuo.readings);
        assert!(shuo.readings.contains(&"shuō".to_string()));
        assert!(local.terms.iter().any(|t| t.term == "不亦"));
        let fa = local_lookup(&conn, "发");
        assert!(fa.char_hints[0].readings.contains(&"fā".to_string()));
        assert!(fa.char_hints[0].readings.contains(&"fǎ".to_string()));
    }

    #[test]
    fn detail_has_heteronyms() {
        let conn = open_test_db();
        let d = lookup_char_detail(&conn, "说");
        assert!(!d.entries.is_empty());
        assert!(d.entries[0].heteronyms.len() >= 2);
    }
}
