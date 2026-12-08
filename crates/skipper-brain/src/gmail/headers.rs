//! `From` and `Subject` as text fit to say.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

const SENDER_MAX: usize = 40;
const SUBJECT_MAX: usize = 120;

/// The display name, or the address if there is none.
pub fn sender(from: &str) -> String {
    let from = from.trim();
    let (name, address) = match from.rsplit_once('<') {
        Some((name, rest)) => (name.trim(), rest.trim_end_matches('>')),
        None => ("", from),
    };
    let name = name.trim_matches('"').replace("\\\"", "\"");
    let name = tidy(&decode(&name));
    let shown = if name.is_empty() { tidy(address) } else { name };
    if shown.is_empty() {
        return "an unknown sender".into();
    }
    cut(shown, SENDER_MAX)
}

pub fn subject(raw: &str) -> String {
    let text = tidy(&decode(raw));
    if text.is_empty() {
        return "(no subject)".into();
    }
    cut(text, SUBJECT_MAX)
}

/// One line: runs of space become one, and nothing invisible that could garble
/// or reorder the rest.
fn tidy(text: &str) -> String {
    let visible: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    visible.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    let kept: String = text.chars().take(max - 3).collect();
    format!("{kept}...")
}

/// RFC 2047 encoded words (`=?charset?B|Q?...?=`). Anything that doesn't
/// decode is left as written.
fn decode(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut after_word = false;
    while let Some(start) = rest.find("=?") {
        let (before, from) = rest.split_at(start);
        match encoded_word(from) {
            Some((word, length)) => {
                // Space between two encoded words isn't part of the text.
                if !(after_word && before.trim().is_empty()) {
                    out.push_str(before);
                }
                out.push_str(&word);
                rest = &from[length..];
                after_word = true;
            }
            None => {
                out.push_str(before);
                out.push_str("=?");
                rest = &from[2..];
                after_word = false;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The word at the start of `text`, and how many bytes it took up.
fn encoded_word(text: &str) -> Option<(String, usize)> {
    let inner = text.strip_prefix("=?")?;
    let (charset, inner) = inner.split_once('?')?;
    let (encoding, inner) = inner.split_once('?')?;
    let (payload, after) = inner.split_once("?=")?;
    let bytes = match encoding {
        "B" | "b" => STANDARD.decode(payload).ok()?,
        "Q" | "q" => quoted(payload)?,
        _ => return None,
    };
    // A language may follow the charset: `utf-8*en`.
    let charset = charset.split('*').next()?.to_ascii_lowercase();
    let word = if matches!(charset.as_str(), "iso-8859-1" | "us-ascii") {
        bytes.iter().map(|&b| char::from(b)).collect()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Some((word, text.len() - after.len()))
}

fn quoted(payload: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut bytes = payload.bytes();
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'_' => b' ',
            b'=' => {
                let digit = |b: Option<u8>| b.and_then(|b| char::from(b).to_digit(16));
                let (high, low) = (digit(bytes.next())?, digit(bytes.next())?);
                u8::try_from(high * 16 + low).ok()?
            }
            other => other,
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sender_is_the_name_or_else_the_address() {
        assert_eq!(sender("Priya Rao <priya@example.com>"), "Priya Rao");
        assert_eq!(sender("\"Rao, Priya\" <priya@example.com>"), "Rao, Priya");
        assert_eq!(sender("<priya@example.com>"), "priya@example.com");
        assert_eq!(sender("priya@example.com"), "priya@example.com");
        assert_eq!(
            sender("=?UTF-8?B?SMOp?= <he@example.com>"),
            "Hé",
            "encoded name"
        );
        assert_eq!(sender(""), "an unknown sender");
    }

    #[test]
    fn encoded_and_untidy_subjects_are_made_readable() {
        assert_eq!(subject(""), "(no subject)");
        assert_eq!(subject("   "), "(no subject)");
        assert_eq!(subject("=?UTF-8?B?SMOp?="), "Hé");
        assert_eq!(subject("=?utf-8?Q?H=C3=A9_you?="), "Hé you");
        assert_eq!(subject("=?ISO-8859-1?Q?caf=E9?="), "café");
        assert_eq!(subject("Re: =?UTF-8?Q?a?= =?UTF-8?Q?b?= c"), "Re: ab c");
        assert_eq!(subject("=?UTF-8?B?!!!?="), "=?UTF-8?B?!!!?=");
        assert_eq!(subject("=?half"), "=?half");
        assert_eq!(subject("a\r\n\tb"), "a b");
        assert_eq!(subject("a\u{202e}b\u{0}c"), "abc");
        assert_eq!(subject("नमस्ते 🎉"), "नमस्ते 🎉");
    }

    #[test]
    fn long_values_are_cut_by_characters() {
        assert_eq!(subject(&"é".repeat(200)), format!("{}...", "é".repeat(117)));
        assert_eq!(subject(&"é".repeat(120)), "é".repeat(120));
        assert_eq!(sender(&"n".repeat(60)), format!("{}...", "n".repeat(37)));
    }
}
