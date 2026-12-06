//! Pure TTML (Timed Text Markup Language) parser for word-by-word AMLL lyrics.

use std::collections::{BTreeMap, HashMap};

use super::{Line, Lyrics, Word};

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        if let Some(prefix) = rest.get(..amp) {
            out.push_str(prefix);
        }
        let after_amp = rest.get(amp + 1..).unwrap_or("");
        let Some(semi) = after_amp.find(';') else {
            out.push('&');
            rest = after_amp;
            continue;
        };
        let entity = after_amp.get(..semi).unwrap_or("");
        let replaced = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity.strip_prefix('#').and_then(|num| {
                let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    num.parse::<u32>().ok()
                };
                code.and_then(char::from_u32)
            }),
        };
        if let Some(ch) = replaced {
            out.push(ch);
            rest = after_amp.get(semi + 1..).unwrap_or("");
        } else {
            out.push('&');
            rest = after_amp;
        }
    }
    out.push_str(rest);
    out
}

/// Parses TTML timestamps (`HH:MM:SS.mmm`, `MM:SS.mmm`, `SS.mmm`, `12.3s`, `1234ms`).
fn parse_ttml_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Some(ms) = s.strip_suffix("ms") {
        let v: f64 = ms.trim().parse().ok()?;
        return (v.is_finite() && v >= 0.0).then_some(v / 1000.0);
    }
    if let Some(sec) = s.strip_suffix('s') {
        let v: f64 = sec.trim().parse().ok()?;
        return (v.is_finite() && v >= 0.0).then_some(v);
    }
    let parts: Vec<&str> = s.split(':').collect();
    let total = match parts.as_slice() {
        [sec] => sec.parse::<f64>().ok()?,
        [min, sec] => {
            let m = min.parse::<f64>().ok()?;
            let sc = sec.parse::<f64>().ok()?;
            m * 60.0 + sc
        }
        [hr, min, sec] => {
            let h = hr.parse::<f64>().ok()?;
            let m = min.parse::<f64>().ok()?;
            let sc = sec.parse::<f64>().ok()?;
            h * 3600.0 + m * 60.0 + sc
        }
        _ => return None,
    };
    (total.is_finite() && total >= 0.0).then_some(total)
}

fn attr_value(tag_inner: &str, name: &str) -> Option<String> {
    let mut rest = tag_inner;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let eq = rest.find('=')?;
        let key = rest.get(..eq)?.trim();
        let key_end = key.rsplit_once(char::is_whitespace).map_or(key, |(_, k)| k);
        let after_eq = rest.get(eq + 1..)?.trim_start();
        let quote = after_eq.chars().next().filter(|&q| q == '"' || q == '\'')?;
        let after_q = after_eq.get(quote.len_utf8()..)?;
        let close = after_q.find(quote)?;
        let val = after_q.get(..close)?;
        if key_end == name {
            return Some(decode_entities(val));
        }
        rest = after_q.get(close + quote.len_utf8()..).unwrap_or("");
    }
    None
}

fn plain_tag_text(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(lt) = rest.find('<') {
        if let Some(txt) = rest.get(..lt) {
            out.push_str(txt);
        }
        let after = rest.get(lt + 1..).unwrap_or("");
        let Some(gt) = after.find('>') else {
            break;
        };
        rest = after.get(gt + 1..).unwrap_or("");
    }
    out.push_str(rest);
    decode_entities(&out).trim().to_string()
}

fn parse_agents(xml: &str) -> BTreeMap<String, String> {
    let mut agents = BTreeMap::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<ttm:agent") {
        let from_tag = rest.get(pos..).unwrap_or("");
        let Some(gt) = from_tag.find('>') else { break };
        let open = from_tag.get(..gt).unwrap_or("");
        let self_closing = open.ends_with('/');
        if let Some(id) = attr_value(open.trim_end_matches('/'), "xml:id") {
            let mut name = String::new();
            if !self_closing {
                let body_start = from_tag.get(gt + 1..).unwrap_or("");
                if let Some(close) = body_start.find("</ttm:agent>") {
                    let body = body_start.get(..close).unwrap_or("");
                    if let Some(ns) = body.find("<ttm:name")
                        && let Some(ngt) = body.get(ns..).and_then(|b| b.find('>'))
                        && let Some(nclose) = body.get(ns + ngt + 1..).and_then(|b| b.find("</ttm:name>"))
                    {
                        let raw_name = body.get(ns + ngt + 1..ns + ngt + 1 + nclose).unwrap_or("");
                        name = plain_tag_text(raw_name);
                    }
                    rest = body_start.get(close + "</ttm:agent>".len()..).unwrap_or("");
                    agents.insert(id, name);
                    continue;
                }
            }
            agents.insert(id, name);
        }
        rest = from_tag.get(gt + 1..).unwrap_or("");
    }
    agents
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpanRole {
    Word,
    Translation,
    Skip,
    Plain,
}

#[derive(Default)]
struct BodyAcc {
    words: Vec<Word>,
    plain_buf: String,
    tr_buf: String,
    tr_lang: Option<String>,
    stack: Vec<SpanRole>,
    cur_word: Option<(f64, Option<f64>, String)>,
    pending_space: bool,
}

impl BodyAcc {
    fn flush_word(&mut self) {
        if let Some((t, end, txt)) = self.cur_word.take()
            && !txt.is_empty()
        {
            self.words.push(Word { time: t, text: txt, end });
        }
    }

    fn push_text(&mut self, txt: &str) {
        if txt.is_empty() || self.stack.contains(&SpanRole::Skip) {
            return;
        }
        if self.stack.contains(&SpanRole::Translation) {
            self.tr_buf.push_str(txt);
            return;
        }
        if let Some((_, _, ref mut wtxt)) = self.cur_word {
            wtxt.push_str(txt);
            return;
        }
        self.plain_buf.push_str(txt);
        if !self.words.is_empty() && txt.chars().any(char::is_whitespace) {
            self.pending_space = true;
        }
    }

    fn handle_span_open(&mut self, after_span: &str, self_close: bool) {
        let attrs = after_span.trim_end_matches('/');
        let role_attr = attr_value(attrs, "ttm:role");
        let role = match role_attr.as_deref() {
            _ if self.stack.contains(&SpanRole::Skip) => SpanRole::Skip,
            _ if self.stack.contains(&SpanRole::Translation) => SpanRole::Translation,
            Some("x-translation") => {
                if self.tr_lang.is_none() {
                    self.tr_lang = attr_value(attrs, "xml:lang");
                }
                SpanRole::Translation
            }
            Some("x-roman") | Some("x-bg") => SpanRole::Skip,
            _ => match attr_value(attrs, "begin").and_then(|v| parse_ttml_time(&v)) {
                Some(b) => {
                    self.flush_word();
                    if self.pending_space
                        && let Some(prev) = self.words.last_mut()
                        && !prev.text.ends_with(char::is_whitespace)
                    {
                        prev.text.push(' ');
                    }
                    self.pending_space = false;
                    let end = attr_value(attrs, "end").and_then(|v| parse_ttml_time(&v));
                    self.cur_word = Some((b, end, String::new()));
                    SpanRole::Word
                }
                None => SpanRole::Plain,
            },
        };
        if self_close {
            if role == SpanRole::Word {
                self.flush_word();
            }
        } else {
            self.stack.push(role);
        }
    }
}

struct ParsedLine {
    line: Line,
    agent: Option<String>,
    translation: String,
    tr_lang: Option<String>,
}

fn parse_p_body(body: &str, p_begin: f64, agent: Option<String>) -> Option<ParsedLine> {
    let mut acc = BodyAcc::default();
    let mut rest = body;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            acc.push_text(&decode_entities(rest));
            break;
        };
        if lt > 0
            && let Some(txt) = rest.get(..lt)
        {
            acc.push_text(&decode_entities(txt));
        }
        let after_lt = rest.get(lt + 1..).unwrap_or("");
        if after_lt.starts_with("!--") {
            let Some(end_c) = after_lt.find("-->") else { break };
            rest = after_lt.get(end_c + 3..).unwrap_or("");
            continue;
        }
        let Some(gt) = after_lt.find('>') else { break };
        let tag = after_lt.get(..gt).unwrap_or("").trim();
        rest = after_lt.get(gt + 1..).unwrap_or("");

        if tag.starts_with("/span") {
            if acc.stack.pop() == Some(SpanRole::Word) {
                acc.flush_word();
                acc.pending_space = false;
            }
        } else if let Some(after_span) = tag.strip_prefix("span")
            && (after_span.is_empty() || after_span.starts_with(char::is_whitespace) || after_span == "/")
        {
            acc.handle_span_open(after_span, tag.ends_with('/'));
        }
    }
    acc.flush_word();
    acc.words.retain(|w| !w.text.trim().is_empty());
    if let Some(last) = acc.words.last_mut() {
        let trimmed = last.text.trim_end();
        if trimmed.len() != last.text.len() {
            last.text = trimmed.to_string();
        }
    }
    if acc.words.windows(2).any(|p| p[1].time + 0.001 < p[0].time) {
        acc.words.clear();
    }
    let text = if acc.words.is_empty() {
        acc.plain_buf.trim().to_string()
    } else {
        acc.words.iter().map(|w| w.text.as_str()).collect::<String>().trim().to_string()
    };
    if text.is_empty() {
        return None;
    }
    let time = acc.words.first().map_or(p_begin, |w| w.time.min(p_begin));
    Some(ParsedLine {
        line: Line { time, text, words: acc.words, singers: Vec::new() },
        agent,
        translation: acc.tr_buf.trim().to_string(),
        tr_lang: acc.tr_lang,
    })
}

/// Parses an AMLL TTML document into `Lyrics` (with `source: "amll"`).
pub fn parse_ttml(xml: &str) -> Option<Lyrics> {
    let agents = parse_agents(xml);
    let mut parsed: Vec<ParsedLine> = Vec::new();
    let mut rest = xml;

    while let Some(pos) = rest.find("<p") {
        let after_p = rest.get(pos + 2..).unwrap_or("");
        if !matches!(after_p.chars().next(), Some('>' | ' ' | '\t' | '\r' | '\n' | '/')) {
            rest = after_p;
            continue;
        }
        let Some(gt) = after_p.find('>') else { break };
        let attrs = after_p.get(..gt).unwrap_or("");
        if attrs.ends_with('/') {
            rest = after_p.get(gt + 1..).unwrap_or("");
            continue;
        }
        let body_and_rest = after_p.get(gt + 1..).unwrap_or("");
        let Some(end_p) = body_and_rest.find("</p>") else { break };
        let body = body_and_rest.get(..end_p).unwrap_or("");
        rest = body_and_rest.get(end_p + 4..).unwrap_or("");

        let Some(begin) = attr_value(attrs, "begin").and_then(|v| parse_ttml_time(&v)) else {
            continue;
        };
        let agent = attr_value(attrs, "ttm:agent").filter(|a| !a.trim().is_empty());
        if let Some(line) = parse_p_body(body, begin, agent) {
            parsed.push(line);
        }
    }

    build_lyrics(parsed, &agents)
}

fn build_lyrics(parsed: Vec<ParsedLine>, agents: &BTreeMap<String, String>) -> Option<Lyrics> {
    if parsed.is_empty() {
        return None;
    }
    let mut parsed = parsed;
    parsed.sort_by(|a, b| a.line.time.total_cmp(&b.line.time));
    let mut singer_idx: HashMap<String, usize> = HashMap::new();
    let mut singers: Vec<String> = Vec::new();
    for item in &parsed {
        if let Some(ref a) = item.agent
            && !singer_idx.contains_key(a)
        {
            singer_idx.insert(a.clone(), singers.len());
            singers.push(agents.get(a).cloned().unwrap_or_default());
        }
    }
    let multi_singer = singers.len() >= 2;
    let has_translation = parsed.iter().any(|p| !p.translation.is_empty());
    let mut tr_lang = parsed.iter().find_map(|p| p.tr_lang.clone()).unwrap_or_default();
    let mut synced = Vec::with_capacity(parsed.len());
    let mut translation = if has_translation { Vec::with_capacity(parsed.len()) } else { Vec::new() };
    for mut item in parsed {
        if multi_singer
            && let Some(ref a) = item.agent
            && let Some(&idx) = singer_idx.get(a)
            && let Ok(idx_u8) = u8::try_from(idx)
        {
            item.line.singers.push(idx_u8);
        }
        if has_translation {
            translation.push(item.translation);
        }
        synced.push(item.line);
    }
    if has_translation && tr_lang.is_empty() {
        tr_lang = crate::translate::lang_of(&translation).unwrap_or("").to_string();
    }
    let plain = synced.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    Some(Lyrics {
        source: "amll".into(),
        synced,
        plain,
        instrumental: false,
        lookup: String::new(),
        voice: String::new(),
        singers: if multi_singer { singers } else { Vec::new() },
        singers_from: if multi_singer { "lyrics".into() } else { String::new() },
        translation,
        translation_lang: if has_translation { tr_lang } else { String::new() },
    })
}

#[cfg(test)]
mod tests {
    use super::super::needs_alignment;
    use super::*;

    // Invented titles, artists, and lyrics throughout (no real song lyrics in fixtures).

    #[test]
    fn parses_word_by_word_ttml_with_spaces_translations_and_agents() {
        let xml = r#"
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
  <head><metadata>
    <ttm:agent xml:id="v1"><ttm:name>Sora</ttm:name></ttm:agent>
    <ttm:agent xml:id="v2"><ttm:name>Haru</ttm:name></ttm:agent>
  </metadata></head>
  <body><div>
    <p begin="00:01.500" end="00:04.000" ttm:agent="v1">
      <span begin="00:01.500" end="00:02.100">Bright</span> <span begin="00:02.200" end="00:03.000">lanterns &amp;</span> <span begin="3.100s" end="3.800s">skies</span>
      <span ttm:role="x-translation" xml:lang="id">Lentera terang &amp; langit</span>
      <span ttm:role="x-roman">ignored romanization</span>
    </p>
    <p begin="00:05.000" end="00:08.000" ttm:agent="v2">
      <span begin="5000ms" end="6000ms">雨</span><span begin="00:06.100" end="00:07.500">の音</span>
      <span ttm:role="x-bg"><span begin="00:07.600" end="00:07.900">(echo)</span></span>
      <span ttm:role="x-translation">The sound of rain</span>
    </p>
  </div></body>
</tt>
"#;
        let l = parse_ttml(xml).expect("ttml parses");
        assert_eq!(l.source, "amll");
        assert_eq!(l.synced.len(), 2);
        assert_eq!(l.synced[0].text, "Bright lanterns & skies");
        assert_eq!(l.synced[0].words.len(), 3);
        assert_eq!(l.synced[0].words[0].text, "Bright ");
        assert_eq!(l.synced[0].words[1].text, "lanterns & ");
        assert_eq!(l.synced[0].words[2].text, "skies");
        assert!((l.synced[0].words[2].time - 3.1).abs() < 1e-6);
        assert_eq!(l.synced[1].text, "雨の音");
        assert_eq!(l.synced[1].words.len(), 2);
        assert!((l.synced[1].words[0].time - 5.0).abs() < 1e-6);
        assert_eq!(l.singers, vec!["Sora", "Haru"]);
        assert_eq!(l.singers_from, "lyrics");
        assert_eq!(l.synced[0].singers, vec![0]);
        assert_eq!(l.synced[1].singers, vec![1]);
        assert_eq!(l.translation, vec!["Lentera terang & langit", "The sound of rain"]);
        assert_eq!(l.translation_lang, "id");
        assert!(!needs_alignment(&l));
    }

    #[test]
    fn malformed_ttml_never_panics_and_handles_cjk_safely() {
        let broken = "<tt><body><p begin=\"00:01.00\"><span begin=\"00:01.00\">日本語</span><!-- unclosed";
        let _ = parse_ttml(broken);
        assert!(parse_ttml("not xml at all あいう").is_none());
        assert_eq!(decode_entities("A &#65; &#x3042; &unknown;"), "A A あ &unknown;");
    }
}
