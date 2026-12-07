//! Structural formatting (fork only): `normalize_input`.
//!
//! The source is reduced to its tokens before it is parsed, so the output does not depend on how
//! the input was laid out (decided): two inputs with the same tokens and comments give the same
//! output. Whitespace between tokens is dropped where the code allows, and kept as one space where
//! two tokens would otherwise merge (`fn f`, `- -x`). Blank lines are dropped: the formatter's
//! rules decide them. A line comment keeps its line, and a comment that started a line still
//! starts one, after a blank line when code comes before it (decided, corpus 263 of 265): not
//! after an opening bracket, `=`, `=>`, an attribute or another comment, and not for `//!`.
//!
//! What rustfmt copies as written is kept as written: the body of `macro_rules!` and of a macro
//! called with braces (`select! { … }`), an item or statement with `#[rustfmt::skip]`, and a file
//! with `#![rustfmt::skip]`. Strings, characters and comments are kept as they are.

/// Where the tokens of a normalized text were written in the original: for each token, its start
/// in the normalized text and its range in the original, in bytes, in order.
#[derive(Default)]
pub(crate) struct TokenMap(Vec<(usize, usize, usize)>);

impl TokenMap {
    /// The original range of the tokens of `lo..hi` in the normalized text: from the start of the
    /// first token that starts in it to the end of the last.
    pub(crate) fn original(&self, lo: usize, hi: usize) -> Option<(usize, usize)> {
        let first = self.0.partition_point(|t| t.0 < lo);
        let end = self.0.partition_point(|t| t.0 < hi);
        (first < end).then(|| (self.0[first].1, self.0[end - 1].2))
    }
}

/// `normalize`, with the `TokenMap` of the result.
pub(crate) fn normalize_mapped(src: &str) -> (String, TokenMap) {
    if src.contains("#![rustfmt::skip]") {
        return (src.to_owned(), TokenMap::default());
    }
    let chars: Vec<char> = src.chars().collect();
    // The byte offset of each character, and of the end.
    let bytes: Vec<usize> = src
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(src.len()))
        .collect();
    let mut map = TokenMap::default();
    let mut out = String::with_capacity(src.len());
    // Whitespace was skipped since the last token.
    let mut gap = false;
    // The last tokens, to recognise `name! {` and `macro_rules! name {`.
    let mut recent: Vec<String> = Vec::new();
    // A `#[rustfmt::skip]` was seen: the next item or statement is kept as written.
    let mut skip_next = false;
    // The last thing written was code (not a comment, an attribute or an opening bracket).
    let mut after_code = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let start = i;
        if c.is_whitespace() {
            i += chars[i..].iter().take_while(|c| c.is_whitespace()).count();
            gap = true;
            continue;
        }
        if starts(&chars, i, "//") {
            // A comment that starts a line keeps starting one.
            let own = own_line(&chars, start);
            if own && !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            let tok: String = chars[start..i].iter().collect();
            // `///` documents what follows, like a comment introduces it; `//!` documents what
            // it is in.
            let doc = tok.starts_with("//!");
            let code = out.trim_end();
            let opened = code.ends_with(['{', '(', '[', '=', '>']) && !code.ends_with("->");
            if own && !doc && after_code && !opened {
                out.push('\n');
            }
            let at = push(&mut out, tok.trim_end(), &mut gap);
            map.0.push((at, bytes[start], bytes[i]));
            out.push('\n');
            after_code = false;
            continue;
        }
        // An attribute: `#[ … ]`, `#![ … ]`.
        if c == '#' && (chars.get(i + 1) == Some(&'[') || starts(&chars, i, "#![")) {
            let open = if chars[i + 1] == '[' { i + 1 } else { i + 2 };
            let end = matching(&chars, open);
            let attr: String = chars[start..end]
                .iter()
                .filter(|c| !c.is_whitespace())
                .collect();
            if attr.contains("rustfmt::skip") && !attr.contains("rustfmt::skip::") {
                skip_next = true;
            }
            // The attribute itself is normalized like any code.
            let inner = normalize_tokens(&chars[start..end]);
            if own_line(&chars, start) && !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            let at = push(&mut out, &inner, &mut gap);
            map.0.push((at, bytes[start], bytes[end]));
            recent.clear();
            after_code = false;
            i = end;
            continue;
        }
        if skip_next {
            // The item or statement after `#[rustfmt::skip]`, as written: up to a `;` outside
            // of brackets, or the `}` that closes its first block.
            skip_next = false;
            let end = item_end(&chars, i);
            let tok: String = chars[start..end].iter().collect();
            let at = push(&mut out, &tok, &mut gap);
            map.0.push((at, bytes[start], bytes[end]));
            recent.clear();
            after_code = true;
            i = end;
            continue;
        }
        if c == '{' && verbatim_braces(&recent) {
            let end = matching(&chars, i);
            let tok: String = chars[start..end].iter().collect();
            let at = push(&mut out, &tok, &mut gap);
            map.0.push((at, bytes[start], bytes[end]));
            recent.clear();
            after_code = true;
            i = end;
            continue;
        }
        // `macro_rules! name ( … )` and `[ … ]`: the rules are kept as written too.
        if (c == '(' || c == '[') && is_macro_rules(&recent) {
            let end = matching(&chars, i);
            let tok: String = chars[start..end].iter().collect();
            let at = push(&mut out, &tok, &mut gap);
            map.0.push((at, bytes[start], bytes[end]));
            recent.clear();
            after_code = true;
            i = end;
            continue;
        }
        i = token_end(&chars, i);
        let tok: String = chars[start..i].iter().collect();
        let at = push(&mut out, &tok, &mut gap);
        map.0.push((at, bytes[start], bytes[i]));
        // A block comment is a comment too.
        after_code = !tok.starts_with("/*");
        recent.push(tok);
        if recent.len() > 3 {
            recent.remove(0);
        }
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    (out, map)
}

/// The tokens of `chars`, an attribute, with the whitespace between them dropped where it can be.
fn normalize_tokens(chars: &[char]) -> String {
    let mut out = String::new();
    let mut gap = false;
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += chars[i..].iter().take_while(|c| c.is_whitespace()).count();
            gap = true;
            continue;
        }
        let start = i;
        i = token_end(chars, i);
        let tok: String = chars[start..i].iter().collect();
        push(&mut out, tok.trim_end(), &mut gap);
        // A line comment ends its line: `#[ derive( Debug, // why`.
        if tok.starts_with("//") {
            out.push('\n');
        }
    }
    out
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn starts(chars: &[char], i: usize, s: &str) -> bool {
    s.chars()
        .enumerate()
        .all(|(k, c)| chars.get(i + k) == Some(&c))
}

/// Whether only whitespace is between the start of the line and `at`.
fn own_line(chars: &[char], at: usize) -> bool {
    chars[..at]
        .iter()
        .rev()
        .take_while(|c| c.is_whitespace())
        .any(|&c| c == '\n')
        || chars[..at].iter().all(|c| c.is_whitespace())
}

/// Appends `tok`, with a space before it when the whitespace skipped before it keeps two tokens
/// apart. Returns where it starts.
fn push(out: &mut String, tok: &str, gap: &mut bool) -> usize {
    if let (Some(last), Some(first)) = (out.chars().last(), tok.chars().next()) {
        let delim = |c: char| "()[]{},;".contains(c);
        // A word next to a literal or `#` would become a prefix or suffix: `return"x"`, `k#x`.
        let quote = |c: char| "\"'#".contains(c);
        let needed = if word(last) && word(first)
            || word(last) && quote(first)
            || quote(last) && word(first)
        {
            true
        } else if last == '\n' || delim(last) || delim(first) {
            false
        } else {
            // Two punctuation tokens could merge: `- -x`, `& &x`, `< <`.
            !word(last) && !word(first) || first == '\'' || last == '\''
        };
        if *gap && needed {
            out.push(' ');
        }
    }
    let at = out.len();
    out.push_str(tok);
    *gap = false;
    at
}

/// The end of the token at `i`: a comment, a string, a character or lifetime, a word or one
/// punctuation character.
fn token_end(chars: &[char], mut i: usize) -> usize {
    let c = chars[i];
    if starts(chars, i, "/*") {
        let mut depth = 0;
        while i < chars.len() {
            if starts(chars, i, "/*") {
                depth += 1;
                i += 2;
            } else if starts(chars, i, "*/") {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    break;
                }
            } else {
                i += 1;
            }
        }
        i
    } else if starts(chars, i, "//") {
        while i < chars.len() && chars[i] != '\n' {
            i += 1;
        }
        i
    } else if c == '"' || ((c == 'r' || c == 'b' || c == 'c') && raw_or_byte_string(&chars[i..])) {
        let start = i;
        while chars[i] != '"' && chars[i] != '#' {
            i += 1;
        }
        let hashes = chars[i..].iter().take_while(|&&h| h == '#').count();
        let raw = hashes > 0 || (i > start && chars[start..i].contains(&'r'));
        i += hashes + 1;
        while i < chars.len() {
            if !raw && chars[i] == '\\' {
                i += 2;
                continue;
            }
            if chars[i] == '"' && chars[i + 1..].iter().take(hashes).all(|&h| h == '#') {
                return i + 1 + hashes;
            }
            i += 1;
        }
        i
    } else if c == '\'' {
        // A character literal or a lifetime.
        if chars.get(i + 1) == Some(&'\\') {
            i += 2;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i + 1
        } else if chars.get(i + 2) == Some(&'\'') {
            i + 3
        } else {
            i += 1;
            while i < chars.len() && word(chars[i]) {
                i += 1;
            }
            i
        }
    } else if word(c) {
        while i < chars.len() && word(chars[i]) {
            i += 1;
        }
        i
    } else {
        i + 1
    }
}

/// Whether `chars` starts a raw string or a byte string: `r"`, `r#"`, `b"`, `br"`, `br#"`, `c"`.
fn raw_or_byte_string(chars: &[char]) -> bool {
    let prefix = chars
        .iter()
        .take_while(|&&c| c == 'b' || c == 'r' || c == 'c')
        .count();
    let hashes = chars[prefix..].iter().take_while(|&&c| c == '#').count();
    let known = matches!(
        &chars[..prefix],
        ['r'] | ['b'] | ['b', 'r'] | ['c'] | ['c', 'r']
    );
    known && chars.get(prefix + hashes) == Some(&'"') && (hashes == 0 || chars[prefix - 1] == 'r')
}

/// The end, past the closing delimiter, of the group that opens at `open`.
fn matching(chars: &[char], open: usize) -> usize {
    let mut depth = 0usize;
    let mut i = open;
    while i < chars.len() {
        match chars[i] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                let end = token_end(chars, i);
                if end > i + 1 {
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    chars.len()
}

/// The end of the item or statement that starts at `i`: past a `;` outside of brackets, or past
/// the `}` that closes its first block.
fn item_end(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() {
        match chars[i] {
            ';' => return i + 1,
            '{' => return matching(chars, i),
            '(' | '[' => i = matching(chars, i),
            c if c.is_whitespace() => i += 1,
            _ => i = token_end(chars, i),
        }
    }
    chars.len()
}

/// After `name!` or `macro_rules! name`: the braces of a macro, kept as written.
fn verbatim_braces(recent: &[String]) -> bool {
    match recent {
        [.., name, bang] if bang == "!" => name.chars().all(word),
        _ => is_macro_rules(recent),
    }
}

/// After `macro_rules! name`.
fn is_macro_rules(recent: &[String]) -> bool {
    matches!(recent, [.., m, bang, name] if m == "macro_rules" && bang == "!"
        && name.chars().all(word))
}

#[cfg(test)]
mod tests {
    use super::normalize_mapped;
    use crate::config::{Config, EmitMode, Verbosity};
    use crate::{Input, Session};

    fn format(src: &str) -> String {
        let mut config = Config::default();
        config.set().normalize_input(true);
        config.set().emit_mode(EmitMode::Stdout);
        config.set().verbose(Verbosity::Quiet);
        let mut out = Vec::new();
        {
            let mut session = Session::new(config, Some(&mut out));
            session.format(Input::Text(src.to_owned())).unwrap();
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn layout_does_not_matter() {
        let a = "fn f() {\n    let a = 1;\n\n\n    let b = a + 1;\n}\n";
        let b = "fn   f( ) {let a=1;let b\n=a+1;}";
        assert_eq!(format(a), format(b));
    }

    #[test]
    fn words_stay_apart_from_literals() {
        let (text, _) = normalize_mapped("fn f() -> &'static str { return \"x\" }\n");
        assert!(text.contains("return \"x\""), "{text}");
    }

    #[test]
    fn token_map_finds_the_original() {
        let src = "fn  f( a :  u8 ) {}\n";
        let (text, map) = normalize_mapped(src);
        let lo = text.find('a').unwrap();
        let hi = text.find("u8").unwrap() + 2;
        let (olo, ohi) = map.original(lo, hi).unwrap();
        assert_eq!(&src[olo..ohi], "a :  u8");
    }

    // Code rustfmt does not format keeps the text it was written with, not the normalized one.
    #[test]
    fn unformatted_code_is_kept_as_written() {
        let attr = "#[ command( name = \"x\", version = VERSION ) ]\nstruct S;\n";
        assert!(format(attr).contains("#[ command( name = \"x\", version = VERSION ) ]"));
        let mac = "fn f() {\n    service!( a : b ; c : d ; );\n}\n";
        assert!(format(mac).contains("service!( a : b ; c : d ; )"));
        let rules = "macro_rules! say\n{\n    ( $x:expr ) => { $x }\n}\n";
        assert!(
            format(rules).contains("macro_rules! say"),
            "{}",
            format(rules)
        );
    }
}
