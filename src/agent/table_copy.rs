//! A table in an agent's message or thought, copied as Markdown or as
//! HTML (OpenSpec change `agents-table-copy`, decision 2).
//!
//! Pure: a [`SourceTable`] in, text out, with no IO, clock or environment
//! (`fcis R1`–`R3`). The model is parser-free: `markdown.rs`, the app's one
//! door to `pulldown-cmark`, reads a table's cells into it
//! ([`crate::agent::markdown::table_at`]), so this module names no parser.
//! What the agent wrote is another process's text, so nothing here panics
//! on it and nothing it holds can become markup: the HTML is built from a
//! closed set of tags ([`Tag`]), every piece of text is escaped, and a link
//! keeps its target only for a scheme that is safe to paste
//! ([`safe_target`]).
//!
//! Both are built when the copy is asked for, never while drawing
//! (`process R14`).

/// A column's alignment as the agent's delimiter row wrote it: `---`,
/// `:---`, `:---:` or `---:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Unset,
    Left,
    Center,
    Right,
}

/// A span of a cell's content: what its start and end wrap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrap {
    Strong,
    Emphasis,
    Strike,
    /// A link, to this target as the agent wrote it.
    Link(String),
}

/// One piece of a cell's inline content, flat: a [`CellItem::Start`] is
/// closed by the [`CellItem::End`] that matches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellItem {
    Text(String),
    Code(String),
    /// A line break: a hard break, or a bare `<br>` in the cell.
    Break,
    Start(Wrap),
    End,
}

/// One cell: its source as written, trimmed, and its content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceCell {
    pub source: String,
    pub items: Vec<CellItem>,
}

/// One table as the agent wrote it: every row as wide as the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTable {
    pub aligns: Vec<Align>,
    pub head: Vec<SourceCell>,
    pub rows: Vec<Vec<SourceCell>>,
}

/// The table as Markdown: a header row, a delimiter row of its alignments
/// and a row per line, each cell as the agent wrote it, so emphasis, links
/// and `\|` stay. Short rows are padded to the header's width. Ends in a
/// line break.
pub fn table_markdown(table: &SourceTable) -> String {
    let width = table.aligns.len().max(table.head.len());
    let mut out = String::new();
    row_markdown(&mut out, table.head.iter().map(|cell| cell.source.as_str()), width);
    let delimiters: Vec<&str> = (0..width)
        .map(|column| match table.aligns.get(column).copied().unwrap_or(Align::Unset) {
            Align::Unset => "---",
            Align::Left => ":---",
            Align::Center => ":---:",
            Align::Right => "---:",
        })
        .collect();
    row_markdown(&mut out, delimiters.into_iter(), width);
    for row in &table.rows {
        row_markdown(&mut out, row.iter().map(|cell| cell.source.as_str()), width);
    }
    out
}

/// One row: `| a | b |`, padded with empty cells to `width`.
fn row_markdown<'a>(out: &mut String, cells: impl Iterator<Item = &'a str>, width: usize) {
    out.push('|');
    let mut count = 0;
    for cell in cells.take(width) {
        out.push(' ');
        out.push_str(cell);
        out.push_str(" |");
        count += 1;
    }
    for _ in count..width {
        out.push_str("  |");
    }
    out.push('\n');
}

/// The elements an HTML copy may hold, and no others can be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Table,
    Thead,
    Tbody,
    Tr,
    Th,
    Td,
    Strong,
    Em,
    Del,
    Code,
    Br,
    A,
}

impl Tag {
    fn name(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Thead => "thead",
            Self::Tbody => "tbody",
            Self::Tr => "tr",
            Self::Th => "th",
            Self::Td => "td",
            Self::Strong => "strong",
            Self::Em => "em",
            Self::Del => "del",
            Self::Code => "code",
            Self::Br => "br",
            Self::A => "a",
        }
    }
}

fn open(out: &mut String, tag: Tag) {
    out.push('<');
    out.push_str(tag.name());
    out.push('>');
}

fn close(out: &mut String, tag: Tag) {
    out.push_str("</");
    out.push_str(tag.name());
    out.push('>');
}

/// `text` with `&`, `<` and `>` escaped, and `"` too in an attribute.
fn escape(out: &mut String, text: &str, attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// Whether a link to `target` may be pasted as a link: only `http`,
/// `https` and `mailto`, written with no leading space and no control
/// character, which a browser would drop from a scheme.
pub fn safe_target(target: &str) -> bool {
    if target.chars().any(char::is_control) {
        return false;
    }
    let Some((scheme, _)) = target.split_once(':') else { return false };
    ["http", "https", "mailto"].iter().any(|safe| scheme.eq_ignore_ascii_case(safe))
}

/// One cell's content.
fn cell_html(out: &mut String, items: &[CellItem]) {
    // For each open span, the element to close, if it made one.
    let mut open_spans: Vec<Option<Tag>> = Vec::new();
    for (at, item) in items.iter().enumerate() {
        match item {
            CellItem::Text(text) => escape(out, text, false),
            CellItem::Code(text) => {
                open(out, Tag::Code);
                escape(out, text, false);
                close(out, Tag::Code);
            }
            CellItem::Break => open(out, Tag::Br),
            CellItem::Start(wrap) => {
                let tag = match wrap {
                    Wrap::Strong => Some(Tag::Strong),
                    Wrap::Emphasis => Some(Tag::Em),
                    Wrap::Strike => Some(Tag::Del),
                    Wrap::Link(target) if safe_target(target) => Some(Tag::A),
                    Wrap::Link(_) => None,
                };
                match (tag, wrap) {
                    (Some(Tag::A), Wrap::Link(target)) => {
                        out.push_str("<a href=\"");
                        escape(out, target, true);
                        out.push_str("\">");
                    }
                    (Some(tag), _) => open(out, tag),
                    (None, _) => {}
                }
                // A link with no text shows its target, as on screen.
                if let (Wrap::Link(target), Some(CellItem::End)) = (wrap, items.get(at + 1)) {
                    escape(out, target, false);
                }
                open_spans.push(tag);
            }
            CellItem::End => {
                if let Some(Some(tag)) = open_spans.pop() {
                    close(out, tag);
                }
            }
        }
    }
    // A span the content left open (never, from the reader) is closed.
    while let Some(span) = open_spans.pop() {
        if let Some(tag) = span {
            close(out, tag);
        }
    }
}

fn row_html(out: &mut String, cells: &[SourceCell], kind: Tag, width: usize) {
    open(out, Tag::Tr);
    for column in 0..width {
        open(out, kind);
        if let Some(cell) = cells.get(column) {
            cell_html(out, &cell.items);
        }
        close(out, kind);
    }
    close(out, Tag::Tr);
    out.push('\n');
}

/// The table as plain HTML: a `table` of a `thead` and a `tbody`, a row to
/// a line, and no attribute but `href`. Alignment is dropped, and so is
/// anything else the closed [`Tag`] set can't say. Ends in a line break.
pub fn table_html(table: &SourceTable) -> String {
    let width = table.aligns.len().max(table.head.len());
    let mut out = String::new();
    open(&mut out, Tag::Table);
    out.push('\n');
    open(&mut out, Tag::Thead);
    out.push('\n');
    row_html(&mut out, &table.head, Tag::Th, width);
    close(&mut out, Tag::Thead);
    out.push('\n');
    if !table.rows.is_empty() {
        open(&mut out, Tag::Tbody);
        out.push('\n');
        for row in &table.rows {
            row_html(&mut out, row, Tag::Td, width);
        }
        close(&mut out, Tag::Tbody);
        out.push('\n');
    }
    close(&mut out, Tag::Table);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::markdown::{render, table_at};

    /// The first table of `source`, read.
    fn read(source: &str) -> SourceTable {
        let parts = render(source);
        let range = parts.iter().find_map(|part| part.tables.first().cloned()).expect("a table");
        table_at(source, range).expect("the table")
    }

    fn markdown(source: &str) -> String {
        table_markdown(&read(source))
    }

    fn html(source: &str) -> String {
        table_html(&read(source))
    }

    /// The spec's Markdown scenario: the header, the same alignments and
    /// the row with its asterisks, a line each.
    #[test]
    fn markdown_keeps_each_cell_as_written_and_rebuilds_the_alignments() {
        assert_eq!(
            markdown("| name | size |\n| :--- | ---: |\n| **a** | 1 |\n"),
            "| name | size |\n| :--- | ---: |\n| **a** | 1 |\n"
        );
        for (delimiter, want) in [("-", "---"), (":-", ":---"), (":-:", ":---:"), ("-:", "---:"), (":---:", ":---:")] {
            let out = markdown(&format!("| a |\n| {delimiter} |\n| 1 |\n"));
            assert_eq!(out.lines().nth(1), Some(format!("| {want} |").as_str()), "{delimiter}");
        }
        // The agent's spacing, pipes, escapes, code, links, line breaks and
        // empty cells are all kept as the cell's source.
        let source = "|a|  b  |c|\n|-|-|-|\n| x \\| y | `z\\|w` | [l](https://e.example/?a=1&b=2) |\n| a<br>b | | *e* |\n";
        assert_eq!(
            markdown(source),
            "| a | b | c |\n| --- | --- | --- |\n| x \\| y | `z\\|w` | [l](https://e.example/?a=1&b=2) |\n| a<br>b |  | *e* |\n"
        );
    }

    #[test]
    fn markdown_pads_short_rows_and_drops_extra_cells() {
        assert_eq!(markdown("| a | b | c |\n| - | - | - |\n| 1 |\n| 1 | 2 | 3 | 4 |\n"), "| a | b | c |\n| --- | --- | --- |\n| 1 |  |  |\n| 1 | 2 | 3 |\n");
        // A hand-built row that is short is padded too.
        let mut table = read("| a | b |\n| - | - |\n| 1 | 2 |\n");
        table.rows[0].pop();
        assert_eq!(table_markdown(&table), "| a | b |\n| --- | --- |\n| 1 |  |\n");
    }

    #[test]
    fn markdown_of_a_quoted_or_listed_table_has_no_markers() {
        let want = "| a | b |\n| --- | --- |\n| 1 | 2 |\n";
        assert_eq!(markdown("> | a | b |\n> | - | - |\n> | 1 | 2 |\n"), want);
        assert_eq!(markdown("- item\n\n  | a | b |\n  | - | - |\n  | 1 | 2 |\n"), want);
    }

    /// The output read back is the same cells and alignments.
    #[test]
    fn the_markdown_reads_back_as_the_same_table() {
        let sources = [
            "| a | b |\n| :- | -: |\n| **x** \\| y | `c` |\n| | [l](https://e.example) |\n",
            "|a|b|c|\n|:-:|-|:-|\n|1|2|\n|é|日本|\\|\n",
            "| עברית | العربية |\n| - | - |\n| שלום | مرحبا |\n",
        ];
        for source in sources {
            let table = read(source);
            let again = read(&table_markdown(&table));
            assert_eq!(again, table, "{source:?}");
        }
    }

    #[test]
    fn a_thousand_rows_make_one_table() {
        let mut source = String::from("| a | b |\n| - | - |\n");
        for n in 0..1000 {
            source.push_str(&format!("| r{n} | c{n} |\n"));
        }
        let table = read(&source);
        let out = table_markdown(&table);
        assert_eq!(out.lines().count(), 1002);
        assert!(out.ends_with("| r999 | c999 |\n"));
        let out = table_html(&table);
        assert_eq!(out.matches("<tr>").count(), 1001);
        assert_eq!(out.matches("<table>").count(), 1);
        assert_eq!(out.matches("<tbody>").count(), 1);
        assert!(out.contains("<tr><td>r999</td><td>c999</td></tr>\n"));
    }

    #[test]
    fn the_html_of_a_small_table_is_exactly_this() {
        assert_eq!(
            html("| Page | Load |\n| :--- | ---: |\n| Home | `310 ms` |\n| **Set** | *a* ~~b~~ |\n"),
            "<table>\n<thead>\n<tr><th>Page</th><th>Load</th></tr>\n</thead>\n<tbody>\n\
             <tr><td>Home</td><td><code>310 ms</code></td></tr>\n\
             <tr><td><strong>Set</strong></td><td><em>a</em> <del>b</del></td></tr>\n\
             </tbody>\n</table>\n"
        );
        // The spec's scenario: the first td holds `<strong>a</strong>`.
        assert!(html("| name | size |\n| :--- | ---: |\n| **a** | 1 |\n").contains("<td><strong>a</strong></td><td>1</td>"));
        // A table with no body rows has no tbody.
        assert_eq!(html("| a |\n| - |\n"), "<table>\n<thead>\n<tr><th>a</th></tr>\n</thead>\n</table>\n");
    }

    #[test]
    fn html_escapes_everything_the_agent_wrote() {
        let out = html("| h |\n| - |\n| <script>x</script> & \"y\" 'z' |\n");
        assert!(out.contains("<td>&lt;script&gt;x&lt;/script&gt; &amp; \"y\" 'z'</td>"), "{out}");
        assert!(!out.contains("<script"), "{out}");
        // Code, a header cell and a link's text escape too.
        let out = html("| <b>h</b> |\n| - |\n| `<img src=x onerror=y>` | \n");
        assert!(out.contains("<th>&lt;b&gt;h&lt;/b&gt;</th>"), "{out}");
        assert!(out.contains("<code>&lt;img src=x onerror=y&gt;</code>"), "{out}");
        let out = html("| h |\n| - |\n| [<i>t</i>](https://e.example) |\n");
        assert!(out.contains("<a href=\"https://e.example\">&lt;i&gt;t&lt;/i&gt;</a>"), "{out}");
        // An entity the agent wrote is text, not its character.
        assert!(html("| h |\n| - |\n| &lt;b&gt; &amp;amp; |\n").contains("<td>&lt;b&gt;"));
    }

    #[test]
    fn each_form_of_a_break_is_a_break_and_nothing_else_is() {
        for tag in ["<br>", "<br/>", "<br />", "<BR>", "<Br />"] {
            let out = html(&format!("| h |\n| - |\n| one{tag}two |\n"));
            assert!(out.contains("<td>one<br>two</td>"), "{tag}: {out}");
        }
        for tag in ["<br class=x>", "<br onclick=y>", "< br>", "<br\t/>", "</br>", "<br/ >"] {
            let out = html(&format!("| h |\n| - |\n| one{tag}two |\n"));
            assert!(!out.contains("<br"), "{tag}: {out}");
            assert!(out.contains("&lt;"), "{tag}: {out}");
        }
    }

    #[test]
    fn links_keep_their_target_only_for_http_https_and_mailto() {
        let link = |target: &str| html(&format!("| h |\n| - |\n| [docs]({target}) |\n"));
        assert!(link("https://example.com/?a=1&b=2").contains("<td><a href=\"https://example.com/?a=1&amp;b=2\">docs</a></td>"));
        assert!(link("http://example.com").contains("<a href=\"http://example.com\">docs</a>"));
        assert!(link("HTTPS://EXAMPLE.COM").contains("<a href=\"HTTPS://EXAMPLE.COM\">"));
        assert!(link("mailto:dev@example.com").contains("<a href=\"mailto:dev@example.com\">docs</a>"));
        for target in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "file:///etc/passwd",
            "data:text/html,x",
            "vbscript:x",
            "ftp://x.example",
            "/relative/path",
            "relative.html",
            "//host/path",
            "#frag",
            "java%0ascript:x",
            "httpx://x.example",
        ] {
            let out = link(target);
            assert!(out.contains("<td>docs</td>"), "{target}: {out}");
            assert!(!out.contains("<a"), "{target}: {out}");
        }
        // A quote in the target can't leave the attribute.
        let out = link("https://e.example/%22onmouseover=%22x");
        assert!(out.contains("href=\"https://e.example/%22onmouseover=%22x\""), "{out}");
        let out = table_html(&SourceTable {
            aligns: vec![Align::Unset],
            head: vec![SourceCell::default()],
            rows: vec![vec![SourceCell {
                source: String::new(),
                items: vec![
                    CellItem::Start(Wrap::Link("https://e.example/\" onmouseover=\"x".into())),
                    CellItem::Text("t".into()),
                    CellItem::End,
                    CellItem::Start(Wrap::Link(" https://lead.example".into())),
                    CellItem::Text("u".into()),
                    CellItem::End,
                    CellItem::Start(Wrap::Link("https://tab\t.example".into())),
                    CellItem::Text("v".into()),
                    CellItem::End,
                ],
            }]],
        });
        assert!(out.contains("<a href=\"https://e.example/&quot; onmouseover=&quot;x\">t</a>"), "{out}");
        assert!(out.contains("uv"), "a leading space or a control character is no link: {out}");
        assert!(!out.contains("lead.example"), "{out}");
        // An autolink and an e-mail autolink.
        assert!(html("| h |\n| - |\n| <https://a.example> <dev@example.com> <javascript:alert(1)> |\n").contains(
            "<a href=\"https://a.example\">https://a.example</a> <a href=\"mailto:dev@example.com\">dev@example.com</a>"
        ));
    }

    /// A link with no text shows its target, as on screen, whether or not
    /// the target may be a link.
    #[test]
    fn a_link_with_no_text_shows_its_target() {
        let cell = |source: &str| html(&format!("| h |\n| - |\n| {source} |\n"));
        assert!(cell("[](https://e.example/x?a=1&b=2)").contains("<td><a href=\"https://e.example/x?a=1&amp;b=2\">https://e.example/x?a=1&amp;b=2</a></td>"));
        assert!(cell("[](javascript:alert(1))").contains("<td>javascript:alert(1)</td>"));
    }

    #[test]
    fn an_image_is_its_alternative_text_and_alignment_is_dropped() {
        let out = html("| a | b |\n| :- | -: |\n| ![the *alt*](https://e.example/p.png) | ![](x.png) |\n");
        assert!(out.contains("<td>the alt</td><td></td>"), "{out}");
        assert!(!out.contains("img") && !out.contains("src"), "{out}");
        assert!(!out.contains("align") && !out.contains("style") && !out.contains("class"), "{out}");
        // A link around an image.
        let out = html("| h |\n| - |\n| [![alt](p.png)](https://e.example) |\n");
        assert!(out.contains("<a href=\"https://e.example\">alt</a>"), "{out}");
    }

    /// Whether `html` holds only the elements the spec lists, and no
    /// attribute but a safe `href`.
    fn only_listed(html: &str) -> Result<(), String> {
        const NAMES: [&str; 12] = ["table", "thead", "tbody", "tr", "th", "td", "strong", "em", "del", "code", "br", "a"];
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            let after = &rest[at + 1..];
            let end = after.find('>').ok_or_else(|| format!("an unclosed tag in {html:?}"))?;
            let tag = &after[..end];
            let (closing, tag) = match tag.strip_prefix('/') {
                Some(tag) => (true, tag),
                None => (false, tag),
            };
            let (name, attributes) = tag.split_once(' ').unwrap_or((tag, ""));
            if !NAMES.contains(&name) {
                return Err(format!("the element {name:?} in {html:?}"));
            }
            if !attributes.is_empty() {
                let safe = name == "a" && !closing && {
                    let value = attributes.strip_prefix("href=\"").and_then(|value| value.strip_suffix('"'));
                    value.is_some_and(|value| !value.contains(['"', '<', '>']) && safe_target(&value.replace("&amp;", "&")))
                };
                if !safe {
                    return Err(format!("the attributes {attributes:?} on {name:?} in {html:?}"));
                }
            }
            rest = &after[end + 1..];
        }
        Ok(())
    }

    #[test]
    fn hostile_cells_never_become_markup() {
        let cells = [
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<a href=\"javascript:x\" onclick=y>t</a>",
            "<svg/onload=alert(1)>",
            "<iframe src=//evil></iframe>",
            "<style>*{}</style>",
            "<td onclick=x>",
            "</td></tr></table><script>x</script>",
            "&lt;script&gt;x&lt;/script&gt;",
            "&#60;script&#62;",
            "[x](javascript:alert(1))",
            "[x](<javascript:alert(1)>)",
            "[x](JAVASCRIPT:alert(1) \"t\")",
            "[x](data:text/html;base64,PHNjcmlwdD4=)",
            "[x]( javascript:x)",
            "[x](vbscript:x)",
            "[x](https://e.example\" onmouseover=\"y)",
            "<javascript:alert(1)>",
            "![x](javascript:alert(1))",
            "`<script>`",
            "<!-- c -->",
            "<![CDATA[x]]>",
            "<br onclick=x>",
            "<br/><script>",
            "**<b>x</b>**",
            "\\<script>",
            "x\u{0}y<script>",
            "<scr<script>ipt>",
            "\" onmouseover=\"x",
            "'><script>",
        ];
        for cell in cells {
            let out = html(&format!("| {cell} |\n| - |\n| {cell} |\n"));
            if let Err(why) = only_listed(&out) {
                panic!("{cell:?}: {why}");
            }
        }
        // All of them in one table, as header and rows.
        let mut source = format!("| {} |\n| - |\n", cells[0]);
        for cell in cells {
            source.push_str(&format!("| {cell} |\n"));
        }
        let out = html(&source);
        if let Err(why) = only_listed(&out) {
            panic!("{why}");
        }
        assert!(!out.contains("<script") && !out.contains("<img") && !out.contains("onerror=alert(1)>"), "{out}");
    }

    /// A cell may hold anything, however it is written: no panic, whatever
    /// the bytes, and the checker above holds for each.
    #[test]
    fn nothing_the_agent_writes_breaks_the_readers() {
        let pieces = [
            "|", "\\", "`", "*", "_", "~", "[", "]", "(", ")", "<", ">", "!", "&", "\"", "'", "\n", "\r\n", " ", "\t", "-", ":", "a", "é", "日", "\u{202e}",
            "\u{0}", "<br>", "javascript:", "https://e.example", "> ", "- ", "  ",
        ];
        // A fixed walk over the pieces, so a failure repeats.
        let mut state = 0x2545_f491_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize
        };
        for _ in 0..300 {
            let mut source = String::from("| h | i |\n| - | - |\n");
            for _ in 0..(next() % 40) {
                source.push_str(pieces[next() % pieces.len()]);
            }
            for part in render(&source) {
                for range in part.tables {
                    let table = table_at(&source, range).expect("a recorded table reads");
                    let out = table_html(&table);
                    if let Err(why) = only_listed(&out) {
                        panic!("{source:?}: {why}");
                    }
                    let _ = table_markdown(&table);
                }
            }
        }
    }

    #[test]
    fn a_table_with_right_to_left_text_and_wide_characters_is_kept_whole() {
        // The last cell holds a right-to-left override.
        let source = "| עברית | العربية |\n| - | - |\n| שלום | مرحبا \u{202e}abc |\n| 日本語 | 🙂 |\n";
        let out = markdown(source);
        assert!(out.contains("| שלום | مرحبا \u{202e}abc |\n"), "{out}");
        assert!(html(source).contains("<td>日本語</td><td>🙂</td>"));
    }

    #[test]
    fn a_table_still_streaming_is_copied_as_far_as_it_has_come() {
        // A row cut in the middle, and a header with no delimiter yet.
        assert_eq!(markdown("| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4"), "| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n");
        assert_eq!(markdown("| a | b |\n| - | - |\n| 1 | 2 |\n| 3"), "| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 |  |\n");
        let out = html("| a | b |\n| - | - |\n| 1 | **2");
        assert!(out.contains("<tr><td>1</td><td>**2</td></tr>"), "{out}");
    }
}
