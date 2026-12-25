//! Link-aware plain text for letter titles and bodies.
//!
//! A letter is plain text, but AI senders regularly include bare URLs or Markdown links.
//! `parse` returns the text to show on screen plus byte ranges that open a URL when clicked.

/// A clickable byte range inside [`Rich::text`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    pub start: usize,
    pub end: usize,
    pub url: String,
    /// True when the visible text is a Markdown label rather than the address itself.
    pub labeled: bool,
}

/// Display text with its links; byte offsets refer to `text`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rich {
    pub text: String,
    pub links: Vec<LinkSpan>,
}

/// Non-empty, trimmed lines of a letter body.
pub fn paragraphs(body: &str) -> Vec<&str> {
    body.lines().map(str::trim).filter(|line| !line.is_empty()).collect()
}

/// Markdown links (`[label](url)`, `[label](<url>)`), angle autolinks (`<https://…>`) and
/// bare `http(s)://`, `www.` and `mailto:` addresses. Everything else is shown unchanged.
pub fn parse(src: &str) -> Rich {
    let mut text = String::new();
    let mut links = Vec::new();
    let mut i = 0usize;
    while i < src.len() {
        let rest = &src[i..];
        let ch = rest.chars().next().expect("index is on a char boundary");

        if ch == '[' {
            if let Some((label, url, consumed)) = parse_markdown(rest) {
                let start = text.len();
                text.push_str(&label);
                let end = text.len();
                push_link(&mut links, start, end, url, true);
                i += consumed;
                continue;
            }
        }
        if ch == '<' {
            if let Some((url, consumed)) = parse_angle(rest) {
                let start = text.len();
                text.push_str(&url);
                let end = text.len();
                push_link(&mut links, start, end, url, false);
                i += consumed;
                continue;
            }
        }
        if is_boundary(src, i) {
            if let Some((shown, url, consumed)) = parse_auto(rest) {
                let start = text.len();
                text.push_str(&shown);
                let end = text.len();
                push_link(&mut links, start, end, url, false);
                i += consumed;
                continue;
            }
        }
        text.push(ch);
        i += ch.len_utf8();
    }
    Rich { text, links }
}

fn push_link(links: &mut Vec<LinkSpan>, start: usize, end: usize, url: String, labeled: bool) {
    if end > start {
        links.push(LinkSpan { start, end, url, labeled });
    }
}

/// A URL must not start in the middle of an ASCII word (`xhttps://…`).
fn is_boundary(src: &str, i: usize) -> bool {
    match src[..i].chars().next_back() {
        Some(prev) => !(prev.is_ascii_alphanumeric() || prev == '_'),
        None => true,
    }
}

fn parse_markdown(rest: &str) -> Option<(String, String, usize)> {
    // `[label](target)` on a single line; brackets and parentheses inside the target balance.
    let bytes = rest.as_bytes();
    let mut j = 1usize;
    while j < bytes.len() {
        match bytes[j] {
            b']' => break,
            b'\n' | b'\r' => return None,
            _ => j += 1,
        }
    }
    if j >= bytes.len() || bytes[j] != b']' || j + 1 >= bytes.len() || bytes[j + 1] != b'(' {
        return None;
    }
    let raw_label = &rest[1..j];
    let label = clean_label(raw_label);
    if label.is_empty() {
        return None;
    }
    let mut depth = 1i32;
    let mut k = j + 2;
    while k < bytes.len() {
        match bytes[k] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            b'\n' | b'\r' => return None,
            _ => {}
        }
        k += 1;
    }
    if depth != 0 || k >= bytes.len() {
        return None;
    }
    let target = target_url(&rest[j + 2..k])?;
    Some((label, target, k + 1))
}

/// Strip the inner text of `( … )`: optional `<…>` wrapper and an optional link title.
fn target_url(inner: &str) -> Option<String> {
    let inner = inner.trim();
    let raw = if let Some(after) = inner.strip_prefix('<') {
        let end = after.find('>')?;
        &after[..end]
    } else {
        inner.split_whitespace().next().unwrap_or("")
    };
    normalize_url(raw)
}

fn parse_angle(rest: &str) -> Option<(String, usize)> {
    let end = rest[1..].find('>')? + 1;
    let inner = &rest[1..end];
    if inner.chars().any(|c| c.is_whitespace() || c == '\\') {
        return None;
    }
    let url = normalize_url(inner)?;
    Some((url, end + 1))
}

/// Bare URLs: `http(s)://…`, `www.…` and `mailto:…`.
fn parse_auto(rest: &str) -> Option<(String, String, usize)> {
    let lower = rest.get(..8).unwrap_or(rest).to_ascii_lowercase();
    let prefix_len = if lower.starts_with("https://") {
        "https://".len()
    } else if lower.starts_with("http://") {
        "http://".len()
    } else if lower.starts_with("mailto:") {
        "mailto:".len()
    } else if lower.starts_with("www.") {
        "www.".len()
    } else {
        return None;
    };

    let run_len: usize = rest
        .chars()
        .take_while(|c| is_url_char(*c))
        .map(char::len_utf8)
        .sum();
    if run_len <= prefix_len {
        return None;
    }
    let (trimmed, _) = trim_url_end(&rest[..run_len]);
    if trimmed.len() <= prefix_len {
        return None;
    }
    let (shown, candidate) = if lower.starts_with("www.") {
        (trimmed.to_string(), format!("https://{trimmed}"))
    } else {
        (trimmed.to_string(), trimmed.to_string())
    };
    let url = normalize_url(&candidate)?;
    Some((shown, url, run_len))
}

fn is_url_char(c: char) -> bool {
    c.is_ascii_graphic() && !matches!(c, '<' | '>' | '"' | '`' | '\\' | '^' | '{' | '|' | '}' | '[' | ']')
}

/// Drop sentence punctuation and unbalanced closing parentheses from the end of a URL.
fn trim_url_end(run: &str) -> (&str, usize) {
    let mut end = run.len();
    loop {
        let part = &run[..end];
        let Some(last) = part.chars().next_back() else { break };
        let drop = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' => true,
            ')' => part.matches(')').count() > part.matches('(').count(),
            _ => false,
        };
        if !drop {
            break;
        }
        end -= last.len_utf8();
    }
    (&run[..end], end)
}

/// Remove simple Markdown emphasis around a label: `**x**`, `*x*`, `` `x` ``, `_x_`.
fn clean_label(raw: &str) -> String {
    let mut s = raw.trim();
    loop {
        let next = if let Some(inner) = s.strip_prefix("**").and_then(|s| s.strip_suffix("**")) {
            Some(inner)
        } else if let Some(inner) = s.strip_prefix("__").and_then(|s| s.strip_suffix("__")) {
            Some(inner)
        } else if let Some(inner) = s.strip_prefix('`').and_then(|s| s.strip_suffix('`')) {
            Some(inner)
        } else if let Some(inner) = s.strip_prefix('*').and_then(|s| s.strip_suffix('*')) {
            Some(inner)
        } else {
            None
        };
        match next {
            Some(inner) if !inner.is_empty() => s = inner.trim(),
            _ => break,
        }
    }
    s.to_string()
}

/// Accept only browser / mail links with a plausible host and return the canonical address.
pub fn normalize_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 2048 {
        return None;
    }
    if raw.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '`' | '\\' | '^' | '{' | '|' | '}' | '[' | ']')) {
        return None;
    }
    let (scheme, rest) = raw.split_once(':')?;
    let lower = scheme.to_ascii_lowercase();
    let ok = match lower.as_str() {
        "http" | "https" => {
            let after = rest.strip_prefix("//")?;
            let cut = after.find(['/', '?', '#']).unwrap_or(after.len());
            let (authority, _) = after.split_at(cut);
            valid_http_authority(authority)
        }
        "mailto" => valid_mailto(rest),
        _ => false,
    };
    if !ok {
        return None;
    }
    let mut out = String::with_capacity(raw.len());
    out.push_str(&lower);
    out.push(':');
    out.push_str(rest);
    Some(out)
}

fn valid_http_authority(authority: &str) -> bool {
    if authority.is_empty() {
        return false;
    }
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if hostport.is_empty() {
        return false;
    }
    let host = match hostport.rsplit_once(':') {
        Some((host, port)) => {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            host
        }
        None => hostport,
    };
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if !host.contains('.') {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

fn valid_mailto(rest: &str) -> bool {
    if rest.is_empty() || rest.starts_with("//") {
        return false;
    }
    let addr = rest.split(['?', '#']).next().unwrap_or("");
    match addr.rsplit_once('@') {
        Some((user, domain)) => {
            !user.is_empty()
                && !domain.is_empty()
                && domain.contains('.')
                && domain.split('.').all(|l| !l.is_empty())
                && !user.contains('@')
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(url: &str, labeled: bool) -> LinkSpan {
        LinkSpan { start: 0, end: 0, url: url.to_string(), labeled }
    }

    fn links_of(src: &str) -> Vec<String> {
        parse(src).links.into_iter().map(|l| l.url).collect()
    }

    #[test]
    fn plain_text_is_untouched() {
        let r = parse("今晚 20:00 发布，版本 v1.530，配置 config.json 不变。");
        assert_eq!(r.text, "今晚 20:00 发布，版本 v1.530，配置 config.json 不变。");
        assert!(r.links.is_empty());
    }

    #[test]
    fn four_urls_in_a_paragraph_keep_their_exact_ranges() {
        let src = "来源：https://ai.engineer/speakers/dax-raad · https://polaris.shopify.com · https://www.shapeof.ai · https://www.microsoft.com/en-us/haxtoolkit/ai-guidelines/";
        let r = parse(src);
        assert_eq!(r.text, src);
        let urls: Vec<_> = r.links.iter().map(|l| &r.text[l.start..l.end]).collect();
        assert_eq!(urls, [
            "https://ai.engineer/speakers/dax-raad",
            "https://polaris.shopify.com",
            "https://www.shapeof.ai",
            "https://www.microsoft.com/en-us/haxtoolkit/ai-guidelines/",
        ]);
        assert!(r.links.iter().all(|l| !l.labeled));
        let _ = link("x", false);
    }

    #[test]
    fn trailing_sentence_punctuation_is_not_part_of_the_link() {
        let r = parse("见 https://example.com/a。另见 https://example.com/b, 以及 (https://example.com/c).");
        assert_eq!(
            r.links.iter().map(|l| &r.text[l.start..l.end]).collect::<Vec<_>>(),
            ["https://example.com/a", "https://example.com/b", "https://example.com/c"]
        );
    }

    #[test]
    fn balanced_parentheses_stay_inside_the_link() {
        let r = parse("https://en.wikipedia.org/wiki/Feihong_(letter)");
        assert_eq!(links_of("https://en.wikipedia.org/wiki/Feihong_(letter)"), ["https://en.wikipedia.org/wiki/Feihong_(letter)"]);
        assert_eq!(r.links.len(), 1);
        let r = parse("（https://en.wikipedia.org/wiki/Feihong_(letter)）");
        assert_eq!(&r.text[r.links[0].start..r.links[0].end], "https://en.wikipedia.org/wiki/Feihong_(letter)");
    }

    #[test]
    fn www_links_get_https_and_are_shown_as_written() {
        let r = parse("官网 www.example.com/docs 已上线");
        assert_eq!(r.text, "官网 www.example.com/docs 已上线");
        assert_eq!(r.links.len(), 1);
        assert_eq!(r.links[0].url, "https://www.example.com/docs");
        assert_eq!(&r.text[r.links[0].start..r.links[0].end], "www.example.com/docs");
    }

    #[test]
    fn markdown_links_show_only_the_label_with_byte_ranges() {
        let src = "看看 [Polaris 文档](https://polaris.shopify.com) 和 [**HAX**](https://www.microsoft.com/haxtoolkit)。";
        let r = parse(src);
        assert_eq!(r.text, "看看 Polaris 文档 和 HAX。");
        assert_eq!(r.links.len(), 2);
        let first = &r.links[0];
        assert_eq!(&r.text[first.start..first.end], "Polaris 文档");
        assert_eq!(first.url, "https://polaris.shopify.com");
        assert!(first.labeled);
        let second = &r.links[1];
        assert_eq!(&r.text[second.start..second.end], "HAX");
        assert_eq!(second.url, "https://www.microsoft.com/haxtoolkit");
    }

    #[test]
    fn markdown_links_accept_angle_targets_titles_and_balanced_parens() {
        let r = parse("[a](<https://example.com/x>)");
        assert_eq!(r.text, "a");
        assert_eq!(r.links[0].url, "https://example.com/x");
        let r = parse("[a](https://example.com/x \"Title\")");
        assert_eq!(r.links[0].url, "https://example.com/x");
        let r = parse("[wiki](https://en.wikipedia.org/wiki/Feihong_(letter))");
        assert_eq!(r.text, "wiki");
        assert_eq!(r.links[0].url, "https://en.wikipedia.org/wiki/Feihong_(letter)");
    }

    #[test]
    fn angle_autolinks_are_linked_and_brackets_hidden() {
        let r = parse("见 <https://example.com/a?b=1> 。");
        assert_eq!(r.text, "见 https://example.com/a?b=1 。");
        assert_eq!(r.links.len(), 1);
        assert_eq!(&r.text[r.links[0].start..r.links[0].end], "https://example.com/a?b=1");
    }

    #[test]
    fn mailto_links_are_supported() {
        let r = parse("联系 mailto:hi@example.com 或 [写信](mailto:team@example.com?subject=Hi)");
        assert_eq!(r.links.len(), 2);
        assert_eq!(r.links[0].url, "mailto:hi@example.com");
        assert_eq!(r.links[1].url, "mailto:team@example.com?subject=Hi");
        assert_eq!(&r.text[r.links[1].start..r.links[1].end], "写信");
    }

    #[test]
    fn junk_is_not_linked() {
        for src in [
            "https://",
            "http://.",
            "www.",
            "www..com",
            "ftp://example.com/file",
            "javascript:alert(1)",
            "xhttps://example.com",
            "https://exa mple.com",
            "[空]()",
            "[x](ftp://example.com)",
            "[x](https://)",
            "mailto:",
            "mailto:@example.com",
            "版本 https://。",
        ] {
            let r = parse(src);
            assert!(r.links.is_empty(), "{src:?} should not link: {:?}", r.links);
        }
    }

    #[test]
    fn scheme_case_is_normalized_but_shown_text_is_preserved() {
        let r = parse("HTTPS://Example.com/Path");
        assert_eq!(r.text, "HTTPS://Example.com/Path");
        assert_eq!(r.links[0].url, "https://Example.com/Path");
    }

    #[test]
    fn chinese_text_directly_after_a_url_is_not_swallowed() {
        let r = parse("详见https://example.com/x即可");
        assert_eq!(r.links.len(), 1);
        assert_eq!(&r.text[r.links[0].start..r.links[0].end], "https://example.com/x");
        assert_eq!(r.text, "详见https://example.com/x即可");
    }

    #[test]
    fn paragraphs_splits_trimmed_non_empty_lines() {
        assert_eq!(paragraphs(" 甲 \n\n 乙\r\n丙\n"), vec!["甲", "乙", "丙"]);
        assert!(paragraphs(" \n\t").is_empty());
    }
}
