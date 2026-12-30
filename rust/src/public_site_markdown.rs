//! The code-owned Markdown subset the public surface renders.
//!
//! ADR-0027 lets an operator publish pages of their own, written in Markdown,
//! and keeps the vocabulary of that Markdown in the binary rather than in a
//! dependency. The subset is closed on purpose:
//!
//! * raw HTML is text, never markup, so an operator cannot inject a tag;
//! * the renderer emits a fixed set of tags and nothing else;
//! * a link keeps only an absolute `http` or `https` URL, a `mailto:`
//!   URL, a fragment, or a relative path, and a refused URL renders as its
//!   own text with no anchor and no destination;
//! * an image keeps only a same-origin path, because the public policy is
//!   `img-src 'self'` and a remote image would be refused by the very
//!   policy that keeps the surface script-free;
//! * a heading id is generated from the heading's own text, so a page cannot
//!   claim an id it did not earn.
//!
//! The rendered HTML is never stored: the source Markdown is the stored fact,
//! and the markup is derived from it on every request.

use std::collections::HashSet;

/// The inline runs one Markdown line can carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Literal text.
    Text(String),
    /// A code span.
    Code(String),
    /// A strong run.
    Strong(Vec<Inline>),
    /// An emphasised run.
    Emphasis(Vec<Inline>),
    /// A link whose destination passed the safe-destination rule.
    Link {
        /// The link's own text.
        text: Vec<Inline>,
        /// The destination, already known to be safe.
        href: String,
    },
    /// An image whose source passed the same-origin rule.
    Image {
        /// The alternative text.
        alt: String,
        /// The source, already known to be same-origin.
        src: String,
    },
    /// A hard line break inside a paragraph.
    HardBreak,
}

/// The block forms the subset carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A heading, at the level the source used.
    Heading {
        /// The heading level, one through four.
        level: u8,
        /// The heading's inline runs.
        text: Vec<Inline>,
    },
    /// A paragraph.
    Paragraph(Vec<Inline>),
    /// A fenced code block.
    CodeBlock {
        /// The language tag the fence carried, when it named one.
        language: Option<String>,
        /// The code, verbatim.
        code: String,
    },
    /// A block quotation, whose content is parsed as blocks.
    Quote(Vec<Block>),
    /// A flat list.
    List {
        /// Whether the list is numbered.
        ordered: bool,
        /// The items, each a run of inline content.
        items: Vec<Vec<Inline>>,
    },
    /// A pipe table.
    Table {
        /// The header row.
        header: Vec<Vec<Inline>>,
        /// The body rows.
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// A thematic break.
    Rule,
}

/// One heading in a document, with the id it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    /// The heading level, one through four.
    pub level: u8,
    /// The generated id, unique within the document.
    pub id: String,
    /// The heading's plain text.
    pub text: String,
}

/// The tags the renderer is allowed to emit.
///
/// The list is closed: the renderer never writes a tag that is not named
/// here, so the shape of a published page is known without reading the
/// renderer.
pub const CLOSED_TAGS: [&str; 24] = [
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "pre",
    "code",
    "blockquote",
    "div",
    "ul",
    "ol",
    "li",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
    "strong",
    "em",
    "a",
    "img",
    "br",
    "hr",
];

/// Parse the subset into its blocks.
pub fn parse(source: &str) -> Vec<Block> {
    parse_nested(source, 0)
}

/// Parse the subset at the given block-quotation depth.
fn parse_nested(source: &str, quote_depth: usize) -> Vec<Block> {
    let mut parser = Parser {
        lines: source.lines().collect(),
        index: 0,
        quote_depth,
    };
    parser.blocks()
}

/// The deepest block quotation the parser will nest.
///
/// A body is bounded only by its stored size, and one `>` marker opens one
/// level, so an unbounded parser would recurse once per marker on a line of
/// them. Past this ceiling the remaining markers stay escaped text.
const MAX_QUOTE_DEPTH: usize = 16;

/// Render parsed blocks as HTML.
pub fn render(blocks: &[Block]) -> String {
    let mut used: HashSet<String> = HashSet::new();
    let mut html = String::new();
    render_blocks(blocks, 1, &mut used, &mut html);
    html
}

/// Parse and render in one step.
pub fn render_markdown(source: &str) -> String {
    render(&parse(source))
}

/// Parse and render as the body of a page that already carries a title.
///
/// The page's own title is the page's one first-level heading, so a heading
/// the body writes at the first level renders at the second level instead.
/// Every deeper heading renders at the level the author wrote, so the body's
/// own outline is the one the author wrote and the closed tag list does not
/// grow by a level.
pub fn render_markdown_body(source: &str) -> String {
    let mut used: HashSet<String> = HashSet::new();
    let mut html = String::new();
    render_blocks(
        &parse(source),
        BODY_FIRST_HEADING_LEVEL,
        &mut used,
        &mut html,
    );
    html
}

/// The level a body's own first-level heading renders at.
///
/// The page carries the title, so the body begins one level below it.
const BODY_FIRST_HEADING_LEVEL: u8 = 2;

/// Render a list of blocks, with the first-level heading moved to the given
/// level.
fn render_blocks(blocks: &[Block], first_level: u8, used: &mut HashSet<String>, html: &mut String) {
    for block in blocks {
        render_block(block, first_level, used, html);
    }
}

/// The headings of a document, in order, with the ids they were given.
pub fn outline(source: &str) -> Vec<OutlineEntry> {
    let blocks = parse(source);
    let mut used: HashSet<String> = HashSet::new();
    let mut entries = Vec::new();
    for block in &blocks {
        if let Block::Heading { level, text } = block {
            let plain = plain_text(text);
            let id = unique_id(&heading_slug(&plain), &mut used);
            entries.push(OutlineEntry {
                level: *level,
                id,
                text: plain,
            });
        }
    }
    entries
}

/// The plain text of a run of inline content.
///
/// The outline, the page summary, and the heading id are all read from the
/// text rather than from the markup, so a heading's id never depends on how
/// the operator happened to emphasise it.
pub fn plain_text(runs: &[Inline]) -> String {
    let mut out = String::new();
    for run in runs {
        match run {
            Inline::Text(text) => out.push_str(text),
            Inline::Code(code) => out.push_str(code),
            Inline::Strong(children) | Inline::Emphasis(children) => {
                out.push_str(&plain_text(children));
            }
            Inline::Link { text, .. } => out.push_str(&plain_text(text)),
            Inline::Image { alt, .. } => out.push_str(alt),
            Inline::HardBreak => out.push(' '),
        }
    }
    out
}

/// Whether a destination begins with two path-separator characters.
///
/// Browsers normalize backslashes to slashes for special schemes, so all four
/// two-character forms (`//`, `\\`, `/\`, and `\/`) resolve to another origin.
fn is_protocol_relative(destination: &str) -> bool {
    let mut bytes = destination.bytes();
    matches!(
        (bytes.next(), bytes.next()),
        (Some(b'/' | b'\\'), Some(b'/' | b'\\'))
    )
}

/// Whether a link destination is one the surface renders as an anchor.
///
/// An absolute `http` or `https` URL, a `mailto:` URL, a fragment, and
/// a relative path are allowed. A protocol-relative URL is not: it names
/// another origin, and the surface only ever links to origins the operator
/// chose. Any other scheme is refused, and a refused destination renders as
/// its own text with no anchor at all.
pub fn safe_href(raw: &str) -> Option<String> {
    let href = raw.trim();
    if href.is_empty() {
        return None;
    }
    if href
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return None;
    }
    if is_protocol_relative(href) {
        return None;
    }
    if let Some(fragment) = href.strip_prefix('#') {
        return if fragment.is_empty() {
            None
        } else {
            Some(href.to_string())
        };
    }
    let lowered = href.to_ascii_lowercase();
    if lowered.starts_with("http://") || lowered.starts_with("https://") {
        return Some(href.to_string());
    }
    if lowered.starts_with("mailto:") {
        return Some(href.to_string());
    }
    if let Some(colon) = href.find(':') {
        let scheme = &href[..colon];
        if !scheme.contains('/') && is_scheme(scheme) {
            return None;
        }
    }
    Some(href.to_string())
}

/// Whether an image source is one the surface renders as an image.
///
/// The public policy admits this origin's own images and nothing else, so an
/// image keeps only a same-origin path. A remote or scheme-bearing source
/// renders as its alternative text instead.
pub fn safe_src(raw: &str) -> Option<String> {
    let src = raw.trim();
    if src.is_empty() {
        return None;
    }
    if src
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return None;
    }
    if is_protocol_relative(src) {
        return None;
    }
    if let Some(colon) = src.find(':') {
        let scheme = &src[..colon];
        if !scheme.contains('/') && is_scheme(scheme) {
            return None;
        }
    }
    Some(src.to_string())
}

/// Whether a string is a URL scheme rather than a path segment.
fn is_scheme(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "+-.".contains(character))
}

/// The parser's view of the source.
struct Parser<'a> {
    /// The source's lines.
    lines: Vec<&'a str>,
    /// The line the parser is on.
    index: usize,
    /// How many block quotations already wrap these lines.
    quote_depth: usize,
}

impl Parser<'_> {
    /// Every block in the source.
    fn blocks(&mut self) -> Vec<Block> {
        let mut blocks = Vec::new();
        while self.index < self.lines.len() {
            let trimmed = self.lines[self.index].trim();
            if trimmed.is_empty() {
                self.index += 1;
                continue;
            }
            if let Some(block) = self.fenced_code(trimmed) {
                blocks.push(block);
                continue;
            }
            if let Some(block) = self.heading(trimmed) {
                blocks.push(block);
                continue;
            }
            if is_rule(trimmed) {
                blocks.push(Block::Rule);
                self.index += 1;
                continue;
            }
            if trimmed.starts_with('>') && self.quote_depth < MAX_QUOTE_DEPTH {
                blocks.push(self.quote());
                continue;
            }
            if list_marker(trimmed).is_some() {
                blocks.push(self.list());
                continue;
            }
            if let Some(block) = self.table() {
                blocks.push(block);
                continue;
            }
            blocks.push(self.paragraph());
        }
        blocks
    }

    /// A fenced code block, when the line opens one.
    fn fenced_code(&mut self, trimmed: &str) -> Option<Block> {
        let rest = trimmed.strip_prefix("```")?;
        let language = rest.trim();
        let language = if language.is_empty() {
            None
        } else {
            Some(language.to_string())
        };
        let mut code: Vec<&str> = Vec::new();
        self.index += 1;
        while self.index < self.lines.len() {
            let candidate = self.lines[self.index].trim_end();
            if candidate.trim_start().starts_with("```") {
                self.index += 1;
                break;
            }
            code.push(candidate);
            self.index += 1;
        }
        Some(Block::CodeBlock {
            language,
            code: code.join("\n"),
        })
    }

    /// A heading, when the line is one.
    fn heading(&mut self, trimmed: &str) -> Option<Block> {
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if hashes == 0 || hashes > 6 {
            return None;
        }
        let rest = &trimmed[hashes..];
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        if rest.starts_with('#') {
            return None;
        }
        let level = u8::try_from(hashes).unwrap_or(4).min(4);
        self.index += 1;
        Some(Block::Heading {
            level,
            text: parse_inline(rest),
        })
    }

    /// A block quotation.
    ///
    /// One marker opens one level. The nested parse carries the depth, so a
    /// line of markers stops nesting at the ceiling and the rest stay text.
    fn quote(&mut self) -> Block {
        let mut inner: Vec<String> = Vec::new();
        while self.index < self.lines.len() {
            let trimmed = self.lines[self.index].trim();
            let Some(content) = trimmed.strip_prefix('>') else {
                break;
            };
            let content = content.strip_prefix(' ').unwrap_or(content);
            inner.push(content.to_string());
            self.index += 1;
        }
        Block::Quote(parse_nested(&inner.join("\n"), self.quote_depth + 1))
    }

    /// A flat list.
    ///
    /// A list ends at a blank line, at a marker of the other kind, or at an
    /// unindented line. An indented line continues the item above it, so a
    /// wrapped item keeps its text.
    fn list(&mut self) -> Block {
        let ordered = list_marker(self.lines[self.index].trim())
            .map(|marker| marker.ordered)
            .unwrap_or(false);
        let mut items: Vec<String> = Vec::new();
        while self.index < self.lines.len() {
            let raw_line = self.lines[self.index];
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(marker) = list_marker(trimmed) {
                if marker.ordered != ordered {
                    break;
                }
                items.push(trimmed[marker.len..].trim().to_string());
                self.index += 1;
                continue;
            }
            if raw_line.starts_with("  ")
                && let Some(item) = items.last_mut()
            {
                item.push(' ');
                item.push_str(trimmed);
                self.index += 1;
                continue;
            }
            break;
        }
        let items = items.iter().map(|item| parse_inline(item)).collect();
        Block::List { ordered, items }
    }

    /// A pipe table, when the line and the one under it form one.
    fn table(&mut self) -> Option<Block> {
        let header_line = self.lines[self.index].trim();
        if !header_line.contains('|') {
            return None;
        }
        let delimiter = self.lines.get(self.index + 1)?.trim();
        if !is_delimiter_row(delimiter) {
            return None;
        }
        let header = split_row(header_line);
        let columns = header.len();
        self.index += 2;
        let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
        while self.index < self.lines.len() {
            let trimmed = self.lines[self.index].trim();
            if trimmed.is_empty() || !trimmed.contains('|') {
                break;
            }
            let mut cells = split_row(trimmed);
            cells.resize(columns, String::new());
            rows.push(cells.iter().map(|cell| parse_inline(cell)).collect());
            self.index += 1;
        }
        Some(Block::Table {
            header: header.iter().map(|cell| parse_inline(cell)).collect(),
            rows,
        })
    }

    /// A paragraph.
    ///
    /// A paragraph ends at a blank line or at the start of another block. The
    /// first line always belongs to it, so the parser always advances.
    fn paragraph(&mut self) -> Block {
        let mut raw: Vec<String> = vec![self.lines[self.index].trim().to_string()];
        self.index += 1;
        while self.index < self.lines.len() {
            let trimmed = self.lines[self.index].trim();
            if trimmed.is_empty() || starts_block(trimmed) {
                break;
            }
            raw.push(trimmed.to_string());
            self.index += 1;
        }
        Block::Paragraph(parse_inline(&raw.join("\n")))
    }
}

/// Whether a line starts a block rather than continuing a paragraph.
fn starts_block(trimmed: &str) -> bool {
    trimmed.starts_with("```")
        || trimmed.starts_with('>')
        || list_marker(trimmed).is_some()
        || is_rule(trimmed)
        || heading_level(trimmed).is_some()
}

/// The heading level a line carries, when it is a heading.
fn heading_level(trimmed: &str) -> Option<u8> {
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    let rest = rest.strip_prefix(' ').unwrap_or(rest);
    if rest.starts_with('#') {
        return None;
    }
    Some(u8::try_from(hashes).unwrap_or(4).min(4))
}

/// Whether a line is a thematic break.
fn is_rule(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && (compact.chars().all(|c| c == '-')
            || compact.chars().all(|c| c == '*')
            || compact.chars().all(|c| c == '_'))
}

/// The marker a list item starts with.
struct ListMarker {
    /// Whether the marker numbers its item.
    ordered: bool,
    /// The marker's own length, so the item's text can be read past it.
    len: usize,
}

/// The list marker a line starts with, when it starts one.
fn list_marker(trimmed: &str) -> Option<ListMarker> {
    for bullet in ['-', '*', '+'] {
        if let Some(rest) = trimmed.strip_prefix(bullet)
            && rest.starts_with(' ')
            && !rest.starts_with("  ")
        {
            return Some(ListMarker {
                ordered: false,
                len: 1,
            });
        }
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && digits <= 9 {
        let rest = &trimmed[digits..];
        if let Some(rest) = rest.strip_prefix('.')
            && rest.starts_with(' ')
            && !rest.starts_with("  ")
        {
            return Some(ListMarker {
                ordered: true,
                len: digits + 1,
            });
        }
    }
    None
}

/// Whether a line is the delimiter row of a pipe table.
fn is_delimiter_row(trimmed: &str) -> bool {
    if !trimmed.contains('|') {
        return false;
    }
    let cells = split_row(trimmed);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let cell = cell.trim().trim_start_matches(':').trim_end_matches(':');
            !cell.is_empty() && cell.chars().all(|c| c == '-')
        })
}

/// The cells of a pipe row.
fn split_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

/// Parse the inline content of one line.
fn parse_inline(source: &str) -> Vec<Inline> {
    let mut runs: Vec<Inline> = Vec::new();
    let mut text = String::new();
    let bytes = source.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => {
                if index + 1 < bytes.len() {
                    let next = bytes[index + 1];
                    if next == b'\n' {
                        flush(&mut runs, &mut text);
                        runs.push(Inline::HardBreak);
                        index += 2;
                        continue;
                    }
                    if next.is_ascii_punctuation() {
                        text.push(next as char);
                        index += 2;
                        continue;
                    }
                }
                text.push('\\');
                index += 1;
            }
            b'`' => match code_span(source, bytes, index) {
                Some((content, end)) => {
                    flush(&mut runs, &mut text);
                    runs.push(Inline::Code(content));
                    index = end;
                }
                None => {
                    text.push('`');
                    index += 1;
                }
            },
            b'*' => match emphasis(source, bytes, index, b'*', 2) {
                Some((children, end)) => {
                    flush(&mut runs, &mut text);
                    runs.push(children);
                    index = end;
                }
                None => {
                    text.push('*');
                    index += 1;
                }
            },
            b'_' => {
                let word_boundary = index == 0 || !is_word_byte(bytes[index - 1]);
                if !word_boundary {
                    text.push('_');
                    index += 1;
                    continue;
                }
                match emphasis(source, bytes, index, b'_', 2) {
                    Some((children, end)) => {
                        flush(&mut runs, &mut text);
                        runs.push(children);
                        index = end;
                    }
                    None => {
                        text.push('_');
                        index += 1;
                    }
                }
            }
            b'!' if index + 1 < bytes.len() && bytes[index + 1] == b'[' => {
                match link(source, bytes, index + 1) {
                    Some((label, destination, end)) => {
                        flush(&mut runs, &mut text);
                        match safe_src(&destination) {
                            Some(src) => runs.push(Inline::Image { alt: label, src }),
                            None => runs.push(Inline::Text(label)),
                        }
                        index = end;
                    }
                    None => {
                        text.push('!');
                        index += 1;
                    }
                }
            }
            b'[' => match link(source, bytes, index) {
                Some((label, destination, end)) => {
                    flush(&mut runs, &mut text);
                    match safe_href(&destination) {
                        Some(href) => runs.push(Inline::Link {
                            text: parse_inline(&label),
                            href,
                        }),
                        None => runs.extend(parse_inline(&label)),
                    }
                    index = end;
                }
                None => {
                    text.push('[');
                    index += 1;
                }
            },
            b'<' => match autolink(source, bytes, index) {
                Some((href, end)) => {
                    flush(&mut runs, &mut text);
                    runs.push(Inline::Link {
                        text: vec![Inline::Text(href.clone())],
                        href,
                    });
                    index = end;
                }
                None => {
                    text.push('<');
                    index += 1;
                }
            },
            b'\n' => {
                if text.ends_with("  ") {
                    while text.ends_with(' ') {
                        text.pop();
                    }
                    flush(&mut runs, &mut text);
                    runs.push(Inline::HardBreak);
                } else {
                    text.push(' ');
                }
                index += 1;
            }
            _ => {
                let character = source[index..].chars().next().unwrap_or(' ');
                text.push(character);
                index += character.len_utf8();
            }
        }
    }
    flush(&mut runs, &mut text);
    runs
}

/// Move the pending text into the run list.
fn flush(runs: &mut Vec<Inline>, text: &mut String) {
    if !text.is_empty() {
        runs.push(Inline::Text(std::mem::take(text)));
    }
}

/// Whether a byte is part of a word.
fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The content and end of a code span that opens at the given index.
fn code_span(source: &str, bytes: &[u8], index: usize) -> Option<(String, usize)> {
    let run = bytes[index..].iter().take_while(|b| **b == b'`').count();
    let content_start = index + run;
    let mut cursor = content_start;
    while cursor < bytes.len() {
        if bytes[cursor] == b'`' {
            let candidate = bytes[cursor..].iter().take_while(|b| **b == b'`').count();
            if candidate == run {
                let content = source[content_start..cursor].trim().to_string();
                return Some((content, cursor + run));
            }
            cursor += candidate;
            continue;
        }
        cursor += 1;
    }
    None
}

/// The strong or emphasised run that opens at the given index.
fn emphasis(
    source: &str,
    bytes: &[u8],
    index: usize,
    marker: u8,
    strong_width: usize,
) -> Option<(Inline, usize)> {
    let run = bytes[index..].iter().take_while(|b| **b == marker).count();
    if run >= strong_width {
        let closing = find_marker(bytes, index + strong_width, marker, strong_width)?;
        if closing > index + strong_width {
            let inner = &source[index + strong_width..closing];
            return Some((Inline::Strong(parse_inline(inner)), closing + strong_width));
        }
    }
    let closing = find_marker(bytes, index + 1, marker, 1)?;
    if closing > index + 1 {
        let inner = &source[index + 1..closing];
        return Some((Inline::Emphasis(parse_inline(inner)), closing + 1));
    }
    None
}

/// The next run of the given width at or after the given index.
fn find_marker(bytes: &[u8], from: usize, marker: u8, width: usize) -> Option<usize> {
    let mut cursor = from;
    while cursor + width <= bytes.len() {
        if bytes[cursor] == marker && bytes[cursor..cursor + width].iter().all(|b| *b == marker) {
            return Some(cursor);
        }
        cursor += 1;
    }
    None
}

/// The label and destination of a link whose bracket is at the given index.
///
/// A destination may hold balanced parentheses, so the closing parenthesis
/// is the one that ends the destination rather than the first one inside
/// it. A destination that is never closed is not a link.
fn link(source: &str, bytes: &[u8], index: usize) -> Option<(String, String, usize)> {
    let close = find_byte(bytes, index + 1, b']')?;
    if bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    let end = closing_paren(bytes, close + 2)?;
    let label = source[index + 1..close].to_string();
    let destination = source[close + 2..end].trim().to_string();
    Some((label, destination, end + 1))
}

/// The index of the parenthesis that closes a link destination.
fn closing_paren(bytes: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut cursor = from;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'(' => depth += 1,
            b')' => {
                if depth == 0 {
                    return Some(cursor);
                }
                depth -= 1;
            }
            b'\\' => cursor += 1,
            _ => {}
        }
        cursor += 1;
    }
    None
}

/// The href and end of an autolink whose angle bracket is at the given index.
///
/// An autolink names an absolute URL or an email address. A bare word
/// between angle brackets is raw HTML, and raw HTML is text here, so it is
/// escaped rather than turned into a link.
fn autolink(source: &str, bytes: &[u8], index: usize) -> Option<(String, usize)> {
    let close = find_byte(bytes, index + 1, b'>')?;
    let inner = source[index + 1..close].trim();
    if inner.is_empty() || inner.contains(char::is_whitespace) {
        return None;
    }
    let href = autolink_href(inner)?;
    Some((href, close + 1))
}

/// The href of an autolink, when it names an absolute URL or an address.
fn autolink_href(inner: &str) -> Option<String> {
    if inner.contains('@') && !inner.contains(':') {
        let (user, host) = inner.split_once('@')?;
        if user.is_empty() || !host.contains('.') {
            return None;
        }
        return Some(format!("mailto:{inner}"));
    }
    let colon = inner.find(':')?;
    if !is_scheme(&inner[..colon]) {
        return None;
    }
    safe_href(inner)
}

/// The next byte equal to the needle at or after the given index.
fn find_byte(bytes: &[u8], from: usize, needle: u8) -> Option<usize> {
    if from >= bytes.len() {
        return None;
    }
    bytes[from..]
        .iter()
        .position(|byte| *byte == needle)
        .map(|offset| from + offset)
}

/// Render one block.
fn render_block(block: &Block, first_level: u8, used: &mut HashSet<String>, html: &mut String) {
    match block {
        Block::Paragraph(runs) => {
            html.push_str("<p>");
            render_inlines(runs, html);
            html.push_str("</p>");
        }
        Block::Heading { level, text } => {
            let id = unique_id(&heading_slug(&plain_text(text)), used);
            let level = if *level == 1 { first_level } else { *level };
            html.push_str(&format!("<h{level} id=\"{id}\">"));
            render_inlines(text, html);
            html.push_str(&format!("</h{level}>"));
        }
        Block::CodeBlock { code, .. } => {
            html.push_str("<pre class=\"site-code\"><code>");
            html.push_str(&escape_text(code));
            html.push_str("</code></pre>");
        }
        Block::Quote(inner) => {
            html.push_str("<blockquote class=\"site-quote\">");
            for block in inner {
                render_block(block, first_level, used, html);
            }
            html.push_str("</blockquote>");
        }
        Block::List { ordered, items } => {
            let tag = if *ordered { "ol" } else { "ul" };
            html.push_str(&format!("<{tag} class=\"site-list\">"));
            for item in items {
                html.push_str("<li>");
                render_inlines(item, html);
                html.push_str("</li>");
            }
            html.push_str(&format!("</{tag}>"));
        }
        Block::Table { header, rows } => {
            html.push_str("<div class=\"site-table-wrap\"><table><thead><tr>");
            for cell in header {
                html.push_str("<th scope=\"col\">");
                render_inlines(cell, html);
                html.push_str("</th>");
            }
            html.push_str("</tr></thead><tbody>");
            for row in rows {
                html.push_str("<tr>");
                for cell in row {
                    html.push_str("<td>");
                    render_inlines(cell, html);
                    html.push_str("</td>");
                }
                html.push_str("</tr>");
            }
            html.push_str("</tbody></table></div>");
        }
        Block::Rule => html.push_str("<hr class=\"site-rule\">"),
    }
}

/// Render a run of inline content.
fn render_inlines(runs: &[Inline], html: &mut String) {
    for run in runs {
        match run {
            Inline::Text(text) => html.push_str(&escape_text(text)),
            Inline::Code(code) => {
                html.push_str("<code>");
                html.push_str(&escape_text(code));
                html.push_str("</code>");
            }
            Inline::Strong(children) => {
                html.push_str("<strong>");
                render_inlines(children, html);
                html.push_str("</strong>");
            }
            Inline::Emphasis(children) => {
                html.push_str("<em>");
                render_inlines(children, html);
                html.push_str("</em>");
            }
            Inline::Link { text, href } => {
                html.push_str(&format!("<a href=\"{}\">", escape_attribute(href)));
                render_inlines(text, html);
                html.push_str("</a>");
            }
            Inline::Image { alt, src } => {
                html.push_str(&format!(
                    "<img src=\"{}\" alt=\"{}\">",
                    escape_attribute(src),
                    escape_attribute(alt)
                ));
            }
            Inline::HardBreak => html.push_str("<br>"),
        }
    }
}

/// Escape the characters that carry meaning in HTML text.
///
/// A quotation mark carries no meaning in text, so it is left alone and
/// code keeps the characters the operator wrote.
fn escape_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for character in raw.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(character),
        }
    }
    out
}

/// Escape the characters that carry meaning in an HTML attribute.
///
/// A quotation mark would close the attribute, so it is escaped here.
fn escape_attribute(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for character in raw.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(character),
        }
    }
    out
}

/// The slug a heading's text earns.
fn heading_slug(text: &str) -> String {
    let mut slug = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "section".to_string()
    } else {
        trimmed
    }
}

/// An id no other heading in the document has.
fn unique_id(base: &str, used: &mut HashSet<String>) -> String {
    let mut candidate = base.to_string();
    let mut counter = 2usize;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}-{counter}");
        counter += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paragraph_renders_as_a_paragraph() {
        assert_eq!(render_markdown("Hello there."), "<p>Hello there.</p>");
    }

    #[test]
    fn raw_html_is_escaped_rather_than_rendered() {
        let html = render_markdown("<script>alert(1)</script>");
        assert!(!html.contains("<script"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
    }

    #[test]
    fn a_fenced_code_block_keeps_its_text_verbatim() {
        let html = render_markdown("```json\n{\"a\": 1}\n```");
        assert_eq!(
            html,
            "<pre class=\"site-code\"><code>{\"a\": 1}</code></pre>"
        );
    }

    #[test]
    fn code_inside_a_fence_is_not_markup() {
        let html = render_markdown("```\n<b>bold</b>\n```");
        assert!(html.contains("&lt;b&gt;"), "{html}");
    }

    #[test]
    fn a_heading_gets_a_generated_id() {
        let html = render_markdown("## Getting started");
        assert_eq!(html, "<h2 id=\"getting-started\">Getting started</h2>");
    }

    #[test]
    fn two_headings_with_the_same_text_get_different_ids() {
        let html = render_markdown("## Notes\n\n## Notes");
        assert!(html.contains("id=\"notes\""), "{html}");
        assert!(html.contains("id=\"notes-2\""), "{html}");
    }

    #[test]
    fn a_strong_run_renders_as_strong() {
        assert_eq!(
            render_markdown("This is **important**."),
            "<p>This is <strong>important</strong>.</p>"
        );
    }

    #[test]
    fn an_emphasised_run_renders_as_emphasis() {
        assert_eq!(
            render_markdown("This is *quiet*."),
            "<p>This is <em>quiet</em>.</p>"
        );
    }

    #[test]
    fn a_code_span_renders_as_code() {
        assert_eq!(
            render_markdown("Call `GET /v1/models`."),
            "<p>Call <code>GET /v1/models</code>.</p>"
        );
    }

    #[test]
    fn a_body_first_level_heading_renders_below_the_page_title() {
        assert_eq!(render_markdown_body("# One"), "<h2 id=\"one\">One</h2>");
    }

    #[test]
    fn a_body_heading_renders_at_the_level_the_author_wrote() {
        assert_eq!(
            render_markdown_body("## Two\n\n### Three\n\n#### Four"),
            "<h2 id=\"two\">Two</h2><h3 id=\"three\">Three</h3><h4 id=\"four\">Four</h4>"
        );
    }

    #[test]
    fn a_body_heading_never_renders_deeper_than_the_closed_tag_list() {
        let html = render_markdown_body("#### Four");
        assert!(html.starts_with("<h4 "), "{html}");
        assert!(!html.contains("<h5"), "{html}");
    }

    #[test]
    fn a_link_renders_as_an_anchor() {
        assert_eq!(
            render_markdown("[Docs](/site/docs)."),
            "<p><a href=\"/site/docs\">Docs</a>.</p>"
        );
    }

    #[test]
    fn an_absolute_link_renders_as_an_anchor() {
        assert_eq!(
            render_markdown("[Docs](https://example.test/guide)."),
            "<p><a href=\"https://example.test/guide\">Docs</a>.</p>"
        );
    }

    #[test]
    fn a_mailto_link_renders_as_an_anchor() {
        assert_eq!(
            render_markdown("[Mail](mailto:ops@example.test)."),
            "<p><a href=\"mailto:ops@example.test\">Mail</a>.</p>"
        );
    }

    #[test]
    fn a_fragment_link_renders_as_an_anchor() {
        assert_eq!(
            render_markdown("[Up](#limits)."),
            "<p><a href=\"#limits\">Up</a>.</p>"
        );
    }

    #[test]
    fn a_javascript_link_renders_as_text_without_an_anchor() {
        let html = render_markdown("[click](javascript:alert(1))");
        assert_eq!(html, "<p>click</p>");
        assert!(!html.contains("javascript:"), "{html}");
    }

    #[test]
    fn a_data_link_renders_as_text_without_an_anchor() {
        let html = render_markdown("[click](data:text/html;base64,AAAA)");
        assert_eq!(html, "<p>click</p>");
    }

    #[test]
    fn a_protocol_relative_link_renders_as_text_without_an_anchor() {
        let html = render_markdown("[click](//elsewhere.test/x)");
        assert_eq!(html, "<p>click</p>");
    }

    #[test]
    fn backslash_protocol_relative_destinations_are_refused() {
        for destination in [
            "//elsewhere.test/x",
            "\\\\elsewhere.test/x",
            "/\\elsewhere.test/x",
            "\\/elsewhere.test/x",
        ] {
            assert!(
                safe_href(destination).is_none(),
                "href must refuse {destination:?}"
            );
            assert!(
                safe_src(destination).is_none(),
                "src must refuse {destination:?}"
            );
            let link = render_markdown(&format!("[click]({destination})"));
            assert_eq!(link, "<p>click</p>", "link {destination:?}: {link}");
            let image = render_markdown(&format!("![chart]({destination})"));
            assert_eq!(image, "<p>chart</p>", "image {destination:?}: {image}");
        }
        assert!(safe_href("/elsewhere.test/x").is_some());
        assert!(safe_src("/elsewhere.test/x").is_some());
    }

    #[test]
    fn a_remote_image_renders_as_its_alternative_text() {
        let html = render_markdown("![chart](https://elsewhere.test/x.png)");
        assert_eq!(html, "<p>chart</p>");
        assert!(!html.contains("<img"), "{html}");
    }

    #[test]
    fn a_same_origin_image_renders_as_an_image() {
        let html = render_markdown("![chart](/site/static/logo/abc)");
        assert_eq!(
            html,
            "<p><img src=\"/site/static/logo/abc\" alt=\"chart\"></p>"
        );
    }

    #[test]
    fn a_pipe_table_renders_as_a_table() {
        let html = render_markdown("| Model | Price |\n| --- | --- |\n| a | 1 |");
        assert!(html.contains("<table>"), "{html}");
        assert!(html.contains("<th scope=\"col\">Model</th>"), "{html}");
        assert!(html.contains("<td>a</td>"), "{html}");
    }

    #[test]
    fn a_flat_list_renders_as_a_list() {
        let html = render_markdown("- one\n- two");
        assert_eq!(
            html,
            "<ul class=\"site-list\"><li>one</li><li>two</li></ul>"
        );
    }

    #[test]
    fn a_numbered_list_renders_as_an_ordered_list() {
        let html = render_markdown("1. one\n2. two");
        assert!(html.starts_with("<ol class=\"site-list\">"), "{html}");
    }

    #[test]
    fn a_block_quote_renders_as_a_quote() {
        let html = render_markdown("> quoted");
        assert_eq!(
            html,
            "<blockquote class=\"site-quote\"><p>quoted</p></blockquote>"
        );
    }

    #[test]
    fn nested_block_quotes_still_nest() {
        let html = render_markdown("> > nested");
        assert_eq!(
            html,
            "<blockquote class=\"site-quote\"><blockquote class=\"site-quote\"><p>nested</p></blockquote></blockquote>"
        );
    }

    #[test]
    fn block_quote_nesting_is_bounded_and_the_excess_is_text() {
        let html = render_markdown(&">".repeat(MAX_QUOTE_DEPTH + 5));
        assert_eq!(html.matches("<blockquote").count(), MAX_QUOTE_DEPTH);
        assert_eq!(html.matches("</blockquote>").count(), MAX_QUOTE_DEPTH);
        assert!(
            html.contains(&format!("<p>{}</p>", "&gt;".repeat(5))),
            "{html}"
        );
    }

    #[test]
    fn a_body_of_block_quote_markers_renders_with_bounded_nesting() {
        let source = ">".repeat(crate::public_site_content::MARKDOWN_PAGE_BODY_MAX);
        let html = render_markdown_body(&source);
        assert_eq!(html.matches("<blockquote").count(), MAX_QUOTE_DEPTH);
        let remaining = crate::public_site_content::MARKDOWN_PAGE_BODY_MAX - MAX_QUOTE_DEPTH;
        assert_eq!(html.matches("&gt;").count(), remaining);
    }

    #[test]
    fn a_thematic_break_renders_as_a_rule() {
        assert_eq!(render_markdown("---"), "<hr class=\"site-rule\">");
    }

    #[test]
    fn the_renderer_emits_only_the_closed_tag_set() {
        let html = render_markdown(
            "# Title\n\nText with **strong**, *emphasis*, `code`, [link](/a).\n\n\
             - item\n\n> quote\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n```\ncode\n```\n\n---\n",
        );
        let mut names: Vec<String> = Vec::new();
        let bytes = html.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            if bytes[index] != b'<' {
                index += 1;
                continue;
            }
            let mut name = String::new();
            let mut cursor = index + 1;
            while cursor < bytes.len() && bytes[cursor].is_ascii_alphanumeric() {
                name.push(bytes[cursor] as char);
                cursor += 1;
            }
            if !name.is_empty() {
                names.push(name);
            }
            index = cursor.max(index + 1);
        }
        assert!(!names.is_empty(), "{html}");
        for name in &names {
            assert!(
                CLOSED_TAGS.contains(&name.as_str()),
                "{name} is not in the closed tag set: {html}"
            );
        }
    }

    #[test]
    fn the_outline_lists_the_headings_with_their_ids() {
        let entries = outline("# Top\n\n## A detail\n\n# Top");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].level, 1);
        assert_eq!(entries[0].id, "top");
        assert_eq!(entries[0].text, "Top");
        assert_eq!(entries[1].id, "a-detail");
        assert_eq!(entries[2].id, "top-2");
    }

    #[test]
    fn an_unclosed_link_marker_renders_as_text() {
        let html = render_markdown("A [bracket and no link.");
        assert_eq!(html, "<p>A [bracket and no link.</p>");
    }

    #[test]
    fn a_quote_in_a_destination_cannot_escape_the_attribute() {
        let html = render_markdown("[x](/a\"onmouseover=\"alert(1))");
        assert!(html.contains("<a href=\""), "{html}");
        assert!(!html.contains("onmouseover=\"alert"), "{html}");
        assert!(html.contains("&quot;"), "{html}");
    }

    #[test]
    fn a_safe_destination_is_the_only_one_that_produces_an_anchor() {
        assert!(safe_href("/site/docs").is_some());
        assert!(safe_href("guide/page").is_some());
        assert!(safe_href("#anchor").is_some());
        assert!(safe_href("https://example.test").is_some());
        assert!(safe_href("http://example.test").is_some());
        assert!(safe_href("mailto:ops@example.test").is_some());
        assert!(safe_href("javascript:alert(1)").is_none());
        assert!(safe_href("data:text/html,x").is_none());
        assert!(safe_href("//elsewhere.test").is_none());
        assert!(safe_href("").is_none());
        assert!(safe_href("/a b").is_none());
    }

    #[test]
    fn an_image_source_is_the_same_origin_or_nothing() {
        assert!(safe_src("/site/static/logo/abc").is_some());
        assert!(safe_src("logo/abc").is_some());
        assert!(safe_src("https://elsewhere.test/x.png").is_none());
        assert!(safe_src("//elsewhere.test/x.png").is_none());
        assert!(safe_src("data:image/png;base64,AAAA").is_none());
        assert!(safe_src("javascript:alert(1)").is_none());
    }
}
