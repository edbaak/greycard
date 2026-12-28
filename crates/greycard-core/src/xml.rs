//! XML parsed for the readers here and in the crates above. We bound a
//! text's attributes and namespaces to more than any real one has:
//! [`parse`] counts them first, in one pass that builds nothing.

/// The parser's lookups of an attribute or a namespace that a text may
/// come to whatever its length, and those for each of its bytes beside. A
/// tag of 400 attributes, more than Lightroom writes in one, comes to
/// 160,000; a day's track of 100 MB to about one a byte.
const MOST_LOOKUPS: u64 = 1 << 26;
const LOOKUPS_A_BYTE: u64 = 4;

/// The longest name, and the longest namespace, believed. Real ones are
/// under a hundred bytes.
const MOST_NAME: usize = 1024;

/// Why an XML text was not read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Past the limits ([`counted`]).
    #[error("too many or too long attributes to read")]
    Attributes,
    #[error(transparent)]
    Xml(#[from] roxmltree::Error),
}

/// `text` as a document, when its attributes and namespaces are within
/// the limits ([`counted`]).
pub fn parse(text: &str) -> Result<roxmltree::Document<'_>, Error> {
    counted(text)?.parse()
}

/// A text within the limits and not yet parsed.
pub struct Counted<'a> {
    text: &'a str,
    /// The lookups the parser makes in it.
    pub lookups: u64,
}

impl<'a> Counted<'a> {
    /// The text as a document.
    pub fn parse(&self) -> Result<roxmltree::Document<'a>, Error> {
        Ok(roxmltree::Document::parse(self.text)?)
    }
}

/// `text` when the parser's lookups in it stay under [`MOST_LOOKUPS`] and
/// [`LOOKUPS_A_BYTE`], and its names under [`MOST_NAME`].
pub fn counted(text: &str) -> Result<Counted<'_>, Error> {
    let most = MOST_LOOKUPS + LOOKUPS_A_BYTE * text.len() as u64;
    match lookups(text.as_bytes(), most) {
        Some(lookups) => Ok(Counted { text, lookups }),
        None => {
            log::warn!(
                "an XML text of {} bytes: too many or too long attributes in its tags; not read",
                text.len()
            );
            Err(Error::Attributes)
        }
    }
}

/// The place of the first `byte` in `text`.
fn find(text: &[u8], byte: u8) -> Option<usize> {
    text.iter().position(|&b| b == byte)
}

/// The lookups the parser makes in `text`, never under what it makes;
/// `None` past `most`, or for a name past [`MOST_NAME`]. The pass follows
/// the text as the parser does, each piece ending where the parser ends
/// it, and stops early only where the parser stops with an error.
fn lookups(text: &[u8], most: u64) -> Option<u64> {
    let mut lookups = 0u64;
    // The namespaces in scope at each open tag: the ones it declares, and
    // its parent's.
    let mut scopes: Vec<u32> = Vec::new();
    let mut at = 0;
    while let Some(open) = find(&text[at..], b'<') {
        at += open + 1;
        let rest = &text[at..];
        // Past the first `end` after `start`, which `rest` begins with.
        let past = |start: &[u8], end: &[u8]| {
            let inside = rest.get(start.len()..)?;
            let i = inside.windows(end.len()).position(|w| w == end)?;
            Some(start.len() + i + end.len())
        };
        let skipped = match rest.first() {
            Some(b'/') => {
                scopes.pop();
                Some(1)
            }
            Some(b'?') => past(b"?", b"?>"),
            Some(b'!') if rest.starts_with(b"!--") => past(b"!--", b"-->"),
            Some(b'!') if rest.starts_with(b"![CDATA[") => past(b"![CDATA[", b"]]>"),
            // A document type, which the parser refuses.
            Some(b'!') => None,
            _ => {
                let tag = Tag::read(rest)?;
                let above = u64::from(scopes.last().copied().unwrap_or(0));
                let (attributes, own) = (u64::from(tag.attributes), u64::from(tag.namespaces));
                let scope = above + own;
                lookups += attributes * attributes + (attributes + 1) * scope;
                // And its parent's, taken over.
                if own > 0 {
                    lookups += scope * scope;
                }
                if lookups > most {
                    return None;
                }
                if tag.open {
                    scopes.push(scope.min(u64::from(u32::MAX)) as u32);
                }
                Some(tag.len)
            }
        };
        match skipped {
            Some(n) => at += n,
            // Unfinished, or refused by the parser here.
            None => break,
        }
    }
    Some(lookups)
}

/// Check that the count of `text` is no lower than what its document
/// holds, when it parses: for the test here and the `xml` fuzz target.
/// Whether it parsed.
#[cfg(any(test, feature = "testing"))]
pub fn check_count(text: &str) -> bool {
    let Ok(document) = parse(text) else {
        return false;
    };
    let held: u64 = document
        .descendants()
        .filter(|n| n.is_element())
        .map(|n| {
            let (attributes, scope) = (n.attributes().len() as u64, n.namespaces().len() as u64);
            // One that declares any takes over its parent's.
            let above = n.parent().filter(|p| p.is_element());
            let declares = match above {
                Some(above) => !n.namespaces().eq(above.namespaces()),
                None => scope > 0,
            };
            let taken = if declares { scope * scope } else { 0 };
            attributes * attributes + (attributes + 1) * scope + taken
        })
        .sum();
    let counted = lookups(text.as_bytes(), u64::MAX).expect("within the limits");
    assert!(counted >= held, "counted {counted} of {held}: {text:?}");
    true
}

/// One start tag as counted.
struct Tag {
    /// Its attributes, the namespaces it declares among them.
    attributes: u32,
    namespaces: u32,
    /// It has content and an end tag, so its namespaces stay in scope.
    open: bool,
    /// Its bytes from after its `<` to after its `>`.
    len: usize,
}

impl Tag {
    /// The tag `text` begins with, after its `<`; `None` for a name or a
    /// namespace past [`MOST_NAME`].
    fn read(text: &[u8]) -> Option<Tag> {
        let mut tag = Tag {
            attributes: 0,
            namespaces: 0,
            open: true,
            len: text.len(),
        };
        // Where the word being read began, and what follows the last
        // value.
        let (mut word, mut since, mut at) = (0, 0, 0);
        while at < text.len() {
            match text[at] {
                b'>' => {
                    tag.open = at == 0 || text[at - 1] != b'/';
                    tag.len = at + 1;
                    break;
                }
                quote @ (b'"' | b'\'') => {
                    // The name before the `=`, spaces around it or not.
                    let said = text[since..at].trim_ascii_end();
                    let said = said.strip_suffix(b"=").unwrap_or(said).trim_ascii_end();
                    let name = said.rsplit(u8::is_ascii_whitespace).next();
                    let Some(end) = find(&text[at + 1..], quote) else {
                        break;
                    };
                    tag.attributes = tag.attributes.saturating_add(1);
                    // As the prefix or as the name after one.
                    if name.is_some_and(|n| n.windows(5).any(|w| w == b"xmlns")) {
                        if end > MOST_NAME {
                            return None;
                        }
                        tag.namespaces = tag.namespaces.saturating_add(1);
                    }
                    at += end + 2;
                    (word, since) = (at, at);
                    continue;
                }
                b' ' | b'\t' | b'\r' | b'\n' => word = at + 1,
                _ if at - word > MOST_NAME => return None,
                _ => {}
            }
            at += 1;
        }
        Some(tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    /// A tag of `n` attributes and `m` namespaces, holding `inside`.
    fn tag(n: usize, m: usize, inside: &str) -> String {
        let mut text = String::from("<a");
        for i in 0..m {
            write!(text, " xmlns:n{i} = 'u{i}'").unwrap();
        }
        for i in 0..n {
            write!(text, " a{i}=\"/>\"").unwrap();
        }
        text + ">" + inside + "</a>"
    }

    /// `n` tags, each in the last with a namespace of its own.
    fn nested(n: usize) -> String {
        let open: String = (0..n).map(|i| format!("<a xmlns:n{i}='u{i}'>")).collect();
        open + &"</a>".repeat(n)
    }

    /// What real files hold parses: hundreds of attributes on a tag, some
    /// tens of namespaces over many short elements, and comments, CDATA,
    /// and instructions with tags within them.
    #[test]
    fn what_a_real_file_holds_is_parsed() {
        let text = tag(2000, 60, &"<n1:li>word</n1:li>".repeat(20_000));
        assert_eq!(parse(&text).unwrap().descendants().count(), 40_002);
        let quiet = "<?p <a b='?><!-- <a b=' --><r><![CDATA[<a b=']]><b c='>'/></r>";
        assert_eq!(parse(quiet).unwrap().descendants().count(), 6);
    }

    /// Texts past the limits are refused.
    #[test]
    fn a_text_past_the_limits_is_refused() {
        for text in [
            tag(20_000, 0, ""),
            tag(0, 20_000, &"<n1:b/>".repeat(20_000)),
            tag(0, 20_000, &"<b xmlns='u'/>".repeat(20_000)),
            tag(0, 2_000, &"<b xmlns='u'/>".repeat(1_000)),
            nested(2_000),
        ] {
            assert!(text.len() < 1 << 20);
            let refused = parse(&text).map(|_| ());
            assert!(matches!(refused, Err(Error::Attributes)), "{refused:?}");
        }
    }

    /// A name or a namespace past [`MOST_NAME`] is refused, and a value
    /// of any length is not.
    #[test]
    fn a_name_is_held_to_a_length_and_a_value_is_not() {
        let long = "x".repeat(MOST_NAME + 1);
        assert!(parse(&format!("<a b='{long}'>{long}</a>")).is_ok());
        assert!(parse(&format!("<a {long}='b'/>")).is_err());
        assert!(parse(&format!("<{long}/>")).is_err());
        assert!(parse(&format!("<a xmlns = '{long}'/>")).is_err());
    }

    /// The count reads a text as the parser does, however its pieces fall:
    /// never fewer attributes or namespaces than the document holds.
    #[test]
    fn the_count_is_never_under_the_document() {
        const PIECES: [&str; 24] = [
            "<!--",
            "-->",
            ">",
            "<?p",
            "?>",
            "?",
            "<![CDATA[",
            "]]>",
            "]",
            "-",
            "!",
            "/",
            "'",
            "\"",
            " ",
            "=",
            "word",
            "<b c='d' e='f'>",
            "<b>",
            "</b>",
            "<n:b n:c = \"'\" />",
            "<b xmlns='u' c='>'/>",
            "<b n:xmlns='u'>",
            "<b xmlnsc='u' xmlns:m='v'>",
        ];
        let (mut seed, mut parsed) = (1u64, 0);
        for _ in 0..200_000 {
            let mut text = String::from("<r xmlns:n='n'>");
            let mut next = || {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (seed >> 33) as usize
            };
            for _ in 0..next() % 9 {
                text.push_str(PIECES[next() % PIECES.len()]);
            }
            text.push_str("</r>");
            parsed += usize::from(check_count(&text));
        }
        assert!(parsed > 20_000, "{parsed}");
        assert!(check_count(&nested(100)));
        assert!(check_count(&tag(3, 100, &"<b xmlns='u' c='d'/>".repeat(9))));
        // And every row of five of these.
        const FEW: [&str; 11] = [
            "",
            "<!--",
            "-->",
            "<?p ",
            "?>",
            "<![CDATA[",
            "]]>",
            ">",
            "<b c=\"",
            "<b c='d' e='f'/>",
            "<b n:xmlns='u'/>",
        ];
        let mut parsed = 0;
        for row in 0..FEW.len().pow(5) {
            let mut text = String::from("<r xmlns:n='n'>");
            for place in 0..5 {
                text.push_str(FEW[row / FEW.len().pow(place) % FEW.len()]);
            }
            parsed += usize::from(check_count(&(text + "</r>")));
        }
        assert!(parsed > 5_000, "{parsed}");
    }

    /// A text cut anywhere is an error of the parser's, not a panic.
    #[test]
    fn a_text_cut_short_is_an_error() {
        let text = "<?p q?><!-- c --><a xmlns:b='c'><![CDATA[d]]><e f='g'/></a>";
        for cut in 0..text.len() {
            assert!(parse(&text[..cut]).is_err(), "{cut}");
        }
        assert!(parse(text).is_ok());
    }
}
