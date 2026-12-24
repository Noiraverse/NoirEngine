//! As much of XML as the files of Tiled use.

/// One element with what is in it.
#[derive(Debug, Default)]
pub(crate) struct Node {
    pub(crate) name: String,
    attrs: Vec<(String, String)>,
    pub(crate) text: String,
    pub(crate) kids: Vec<Node>,
}

/// How many elements may be inside one another. Tiled needs about ten.
const DEEPEST: usize = 64;

impl Node {
    pub(crate) fn get(&self, attr: &str) -> Option<&str> {
        let found = self.attrs.iter().find(|(n, _)| n == attr);
        found.map(|(_, v)| v.as_str())
    }

    /// The first element of this name right inside this one.
    pub(crate) fn kid(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
}

/// The outermost element of a file.
pub(crate) fn parse(text: &str) -> Result<Node, String> {
    // The elements that are still open. The first one stands for the file.
    let mut open = vec![Node::default()];
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        let depth = open.len();
        let inside = open.last_mut().expect("the file stays open");
        inside.text.push_str(&plain(&rest[..at]));
        rest = &rest[at..];
        let skipped = [
            ("<!--", "-->"),
            ("<![CDATA[", "]]>"),
            ("<?", "?>"),
            ("<!", ">"),
        ];
        if let Some((start, end)) = skipped.iter().find(|(start, _)| rest.starts_with(start)) {
            let body = &rest[start.len()..];
            let n = body.find(end).ok_or("it ends in the middle.")?;
            if *start == "<![CDATA[" {
                inside.text.push_str(&body[..n]);
            }
            rest = &body[n + end.len()..];
            continue;
        }
        let n = tag_end(rest).ok_or("it ends in the middle.")?;
        let tag = &rest[1..n];
        rest = &rest[n + 1..];
        let done = if let Some(name) = tag.strip_prefix('/') {
            if depth == 1 || inside.name != name.trim() {
                return Err(format!("`</{}>` closes nothing.", name.trim()));
            }
            true
        } else {
            if depth > DEEPEST {
                return Err(format!(
                    "more than {DEEPEST} elements are inside one another."
                ));
            }
            let body = tag.strip_suffix('/');
            open.push(element(body.unwrap_or(tag))?);
            body.is_some()
        };
        if done {
            let node = open.pop().expect("one is open");
            open.last_mut()
                .expect("the file stays open")
                .kids
                .push(node);
        }
    }
    match open.pop() {
        Some(mut file) if open.is_empty() => file.kids.pop().ok_or("it has no XML in it.".into()),
        _ => Err("it ends in the middle.".into()),
    }
}

/// Where the tag ends that `text` starts with. A `>` in quotes doesn't end it.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    text.bytes().position(|b| {
        match quote {
            Some(q) if q == b => quote = None,
            None if b == b'"' || b == b'\'' => quote = Some(b),
            _ => {}
        }
        quote.is_none() && b == b'>'
    })
}

fn element(tag: &str) -> Result<Node, String> {
    let (name, mut rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
    let mut attrs = Vec::new();
    while let Some((attr, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let quoted = after.chars().next().filter(|q| ['"', '\''].contains(q));
        let (value, after) = quoted
            .and_then(|q| after[1..].split_once(q))
            .ok_or_else(|| format!("`{}` in `<{name}>` has no value in quotes.", attr.trim()))?;
        attrs.push((attr.trim().to_string(), plain(value)));
        rest = after;
    }
    Ok(Node {
        name: name.to_string(),
        attrs,
        ..Node::default()
    })
}

/// Text with `&lt;` and the like as the characters that they stand for.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut parts = text.split('&');
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let known = part.split_once(';').and_then(|(code, after)| {
            let c = match code {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let n = code.strip_prefix('#')?;
                    let n = match n.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => n.parse(),
                    };
                    char::from_u32(n.ok()?)?
                }
            };
            Some((c, after))
        });
        match known {
            Some((c, after)) => {
                out.push(c);
                out.push_str(after);
            }
            None => {
                out.push('&');
                out.push_str(part);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_tiled_writes() {
        let text = "<?xml version=\"1.0\"?>\n<!DOCTYPE map>\n<map a=\"1 &lt; &#x32;\" b='x>y'>\n\
             <!-- <not> --><one/><two c = \"&amp;&no;\">1,<![CDATA[<2>]]></two>\n</map>\n";
        let map = parse(text).unwrap();
        assert_eq!((map.name.as_str(), map.kids.len()), ("map", 2));
        assert_eq!((map.get("a"), map.get("b")), (Some("1 < 2"), Some("x>y")));
        let two = map.kid("two").unwrap();
        assert_eq!((two.get("c"), two.text.as_str()), (Some("&&no;"), "1,<2>"));
    }

    #[test]
    fn damaged_files_are_refused() {
        for (text, why) in [
            ("", "no XML"),
            ("hello", "no XML"),
            ("<map", "the middle"),
            ("<map>", "the middle"),
            ("<map><!-- ", "the middle"),
            ("<map a=\"></map>", "the middle"),
            ("<map></mop>", "closes nothing"),
            ("</map>", "closes nothing"),
            ("<map a=1></map>", "in quotes"),
            ("<map a=\u{e9}></map>", "in quotes"),
            (&"<a>".repeat(100_000), "inside one another"),
        ] {
            let e = parse(text).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
    }
}
