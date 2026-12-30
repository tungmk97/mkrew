//! What Ctrl+C in the Files Markdown preview puts on the clipboard (SPEC §12A, ADR 0148): the
//! selection as Markdown for editors and terminals, and as HTML for apps that show formatted
//! text. Pure and tested headlessly.

use std::fmt::Write as _;

use crate::docs::{self, Shown};
use crate::markdown::{Align, Block, BlockKind, Item, Row, Run};
use crate::preview_select::{self, Selection};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    pub text: String,
    pub html: String,
}

/// The selection with its formatting; `None` when nothing is selected. Text inside one code
/// block, or in one style inside one block, is copied without Markdown marks: a command or a
/// word is pasted as it reads.
pub fn copy(shown: &Shown, selection: &Selection) -> Option<Copied> {
    if selection.is_empty() {
        return None;
    }
    let first = selection.anchor.min(selection.head).block;
    let last = selection.anchor.max(selection.head).block;
    let mut picked = Vec::new();
    for index in first..=last {
        let Some(block) = shown.blocks.get(index) else {
            break;
        };
        let inner = index > first && index < last;
        let whole = inner || covers(shown, block, index, selection);
        let part = if whole {
            Some(block.clone())
        } else {
            clip_block(block, shown, selection, index, &mut 0)
        };
        if let Some(part) = part {
            picked.push((part, whole));
        }
    }
    let mut html = String::new();
    for (block, _) in &picked {
        push_html(&mut html, block);
    }
    let text = match picked.as_slice() {
        [] => return None,
        [(block, _)] if is_plain(block) => preview_select::copy_text(shown, selection),
        _ => (picked.iter())
            .map(|(block, whole)| {
                // A whole block keeps the author's own Markdown.
                (whole.then(|| docs::source_text(&shown.lines, block.lines.start, block.lines.end)))
                    .flatten()
                    .unwrap_or_else(|| markdown(block))
                    .trim_end()
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
    };
    (!text.is_empty()).then_some(Copied { text, html })
}

/// Whether every text of block `index` is selected.
fn covers(shown: &Shown, block: &Block, index: usize, selection: &Selection) -> bool {
    let flat = preview_select::flat(block, shown);
    !flat.pieces.is_empty()
        && flat.pieces.iter().enumerate().all(|(piece, text)| {
            text.is_empty()
                || (selection.range_in(index, piece))
                    .is_some_and(|range| range.start == 0 && range.end >= text.len())
        })
}

fn is_plain(block: &Block) -> bool {
    match &block.kind {
        BlockKind::Code { .. } => true,
        BlockKind::Paragraph(runs) | BlockKind::Heading { runs, .. } => runs.len() == 1,
        BlockKind::List { items, .. } => match items.as_slice() {
            [item] => matches!(item.blocks.as_slice(), [block] if is_plain(block)),
            _ => false,
        },
        BlockKind::Quote { blocks, .. } => {
            matches!(blocks.as_slice(), [block] if is_plain(block))
        }
        BlockKind::Table { head, rows, .. } => {
            let cells = std::iter::once(head).chain(rows).flat_map(|row| &row.cells);
            cells.filter(|cell| !cell.is_empty()).count() == 1
        }
        BlockKind::Rule | BlockKind::Html(_) | BlockKind::FrontMatter(_) => false,
    }
}

/// The selected part of `block`; `piece` counts the texts passed, in the order of
/// [`preview_select::flat`].
fn clip_block(
    block: &Block,
    shown: &Shown,
    selection: &Selection,
    index: usize,
    piece: &mut usize,
) -> Option<Block> {
    let mut runs_of = |runs: &[Run]| clip_runs(runs, selection, index, piece);
    let kind = match &block.kind {
        BlockKind::Heading { level, runs } => {
            let runs = runs_of(runs);
            (!runs.is_empty()).then_some(BlockKind::Heading {
                level: *level,
                runs,
            })
        }
        BlockKind::Paragraph(runs) if runs.is_empty() => None,
        BlockKind::Paragraph(runs) => {
            let runs = runs_of(runs);
            (!runs.is_empty()).then_some(BlockKind::Paragraph(runs))
        }
        BlockKind::Table {
            aligns,
            widths,
            head,
            rows,
        } => {
            let mut row_of = |row: &Row| Row {
                cells: row.cells.iter().map(|cell| runs_of(cell)).collect(),
                lines: row.lines,
            };
            let filled = |row: &Row| row.cells.iter().any(|cell| !cell.is_empty());
            let head = row_of(head);
            let rows: Vec<Row> = rows.iter().map(&mut row_of).filter(|r| filled(r)).collect();
            (filled(&head) || !rows.is_empty()).then(|| BlockKind::Table {
                aligns: aligns.clone(),
                widths: widths.clone(),
                head,
                rows,
            })
        }
        BlockKind::List { start, items } => {
            let mut first = *start;
            let mut kept: Vec<Item> = Vec::new();
            for (at, item) in items.iter().enumerate() {
                let blocks = clip_blocks(&item.blocks, shown, selection, index, piece);
                if blocks.is_empty() {
                    continue;
                }
                if kept.is_empty() {
                    first = start.map(|start| start + at as u64);
                }
                kept.push(Item {
                    checked: item.checked,
                    blocks,
                    lines: item.lines,
                });
            }
            (!kept.is_empty()).then_some(BlockKind::List {
                start: first,
                items: kept,
            })
        }
        BlockKind::Quote { alert, blocks } => {
            let blocks = clip_blocks(blocks, shown, selection, index, piece);
            (!blocks.is_empty()).then_some(BlockKind::Quote {
                alert: *alert,
                blocks,
            })
        }
        BlockKind::Code { lang, text } => {
            let flat = preview_select::flat(block, shown);
            let from = *piece;
            *piece += flat.pieces.len();
            let table = matches!(shown.tables.get(&block.lines.start), Some(Ok(_)));
            let picked: Vec<&str> = (flat.pieces.iter().enumerate())
                .filter_map(|(at, range)| {
                    let line = &flat.text[range.clone()];
                    let picked = selection.range_in(index, from + at)?;
                    line.get(picked.start.min(line.len())..picked.end.min(line.len()))
                })
                .collect();
            // A drawn CSV table goes whole: a part of a record is no CSV.
            (!picked.is_empty()).then(|| BlockKind::Code {
                lang: lang.clone(),
                text: if table {
                    text.clone()
                } else {
                    picked.join("\n")
                },
            })
        }
        BlockKind::Rule | BlockKind::Html(_) | BlockKind::FrontMatter(_) => None,
    }?;
    Some(Block {
        kind,
        lines: block.lines,
    })
}

fn clip_blocks(
    blocks: &[Block],
    shown: &Shown,
    selection: &Selection,
    index: usize,
    piece: &mut usize,
) -> Vec<Block> {
    (blocks.iter())
        .filter_map(|block| clip_block(block, shown, selection, index, piece))
        .collect()
}

fn clip_runs(runs: &[Run], selection: &Selection, index: usize, piece: &mut usize) -> Vec<Run> {
    let picked = selection.range_in(index, *piece);
    *piece += 1;
    let Some(picked) = picked else {
        return Vec::new();
    };
    let mut at = 0;
    (runs.iter())
        .filter_map(|run| {
            let from = picked.start.saturating_sub(at).min(run.text.len());
            let to = picked.end.saturating_sub(at).min(run.text.len());
            at += run.text.len();
            let text = run.text.get(from..to).filter(|text| !text.is_empty())?;
            Some(Run {
                text: text.to_owned(),
                ..run.clone()
            })
        })
        .collect()
}

// ponytail: marks that are plain text in the note (`\*`) are not escaped again in a part of a
// block; whole blocks keep their source. Escape here if such a part is ever pasted wrong.
fn markdown(block: &Block) -> String {
    match &block.kind {
        BlockKind::Heading { level, runs } => {
            format!("{} {}", "#".repeat(usize::from(*level)), inline(runs))
        }
        BlockKind::Paragraph(runs) => inline(runs),
        BlockKind::List { start, items } => {
            let items = items.iter().enumerate().map(|(at, item)| {
                let marker = match start {
                    Some(start) => format!("{}. ", start + at as u64),
                    None => "- ".to_owned(),
                };
                let check = match item.checked {
                    Some(true) => "[x] ",
                    Some(false) => "[ ] ",
                    None => "",
                };
                let body = item.blocks.iter().map(markdown).collect::<Vec<_>>();
                let body = body
                    .join("\n")
                    .replace('\n', &format!("\n{}", " ".repeat(marker.len())));
                format!("{marker}{check}{body}")
            });
            items.collect::<Vec<_>>().join("\n")
        }
        BlockKind::Quote { blocks, .. } => {
            let body = blocks.iter().map(markdown).collect::<Vec<_>>().join("\n\n");
            let lines = body.lines().map(|line| format!("> {line}"));
            lines.collect::<Vec<_>>().join("\n")
        }
        BlockKind::Code { lang, text } => {
            // Longer than any run of backticks inside.
            let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat(longest.max(2) + 1);
            format!("{fence}{}\n{text}\n{fence}", lang.as_deref().unwrap_or(""))
        }
        BlockKind::Table {
            aligns, head, rows, ..
        } => {
            let row = |row: &Row| {
                let cells = row
                    .cells
                    .iter()
                    .map(|cell| inline(cell).replace('|', "\\|"));
                format!("| {} |", cells.collect::<Vec<_>>().join(" | "))
            };
            let rule = aligns.iter().map(|align| match align {
                Align::Default => "---",
                Align::Left => ":--",
                Align::Center => ":-:",
                Align::Right => "--:",
            });
            let mut lines = vec![
                row(head),
                format!("| {} |", rule.collect::<Vec<_>>().join(" | ")),
            ];
            lines.extend(rows.iter().map(row));
            lines.join("\n")
        }
        BlockKind::Rule => "---".to_owned(),
        BlockKind::Html(text) => text.clone(),
        BlockKind::FrontMatter(text) => format!("---\n{text}\n---"),
    }
}

fn inline(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        // Marks hug the text: `** bold**` is not bold.
        let body = run.text.trim();
        if body.is_empty() {
            out.push_str(&run.text);
            continue;
        }
        let lead = &run.text[..run.text.len() - run.text.trim_start().len()];
        let tail = &run.text[run.text.trim_end().len()..];
        let mut marked = if run.style.code {
            format!("`{body}`")
        } else {
            body.to_owned()
        };
        for (on, mark) in [
            (run.style.italic, "*"),
            (run.style.bold, "**"),
            (run.style.strike, "~~"),
        ] {
            if on {
                marked = format!("{mark}{marked}{mark}");
            }
        }
        if let Some(link) = &run.link {
            marked = format!("[{marked}]({link})");
        }
        out.push_str(lead);
        out.push_str(&marked);
        out.push_str(tail);
    }
    out
}

fn push_html(out: &mut String, block: &Block) {
    match &block.kind {
        BlockKind::Heading { level, runs } => {
            let _ = write!(out, "<h{level}>{}</h{level}>", inline_html(runs));
        }
        BlockKind::Paragraph(runs) => {
            let _ = write!(out, "<p>{}</p>", inline_html(runs));
        }
        BlockKind::List { start, items } => {
            match start {
                Some(start) => {
                    let _ = write!(out, "<ol start=\"{start}\">");
                }
                None => out.push_str("<ul>"),
            }
            for item in items {
                out.push_str("<li>");
                match item.checked {
                    Some(true) => out.push_str("☑ "),
                    Some(false) => out.push_str("☐ "),
                    None => {}
                }
                for (at, block) in item.blocks.iter().enumerate() {
                    match &block.kind {
                        // No paragraph around an item's own text: Word would space it out.
                        BlockKind::Paragraph(runs) if at == 0 => out.push_str(&inline_html(runs)),
                        _ => push_html(out, block),
                    }
                }
                out.push_str("</li>");
            }
            out.push_str(if start.is_some() { "</ol>" } else { "</ul>" });
        }
        BlockKind::Quote { blocks, .. } => {
            out.push_str("<blockquote>");
            for block in blocks {
                push_html(out, block);
            }
            out.push_str("</blockquote>");
        }
        BlockKind::Code { text, .. } | BlockKind::Html(text) | BlockKind::FrontMatter(text) => {
            let _ = write!(out, "<pre><code>{}</code></pre>", escape(text));
        }
        BlockKind::Table {
            aligns, head, rows, ..
        } => {
            out.push_str("<table border=\"1\" style=\"border-collapse:collapse\">");
            for (at, row) in std::iter::once(head).chain(rows).enumerate() {
                let tag = if at == 0 { "th" } else { "td" };
                out.push_str("<tr>");
                for (column, cell) in row.cells.iter().enumerate() {
                    let align = match aligns.get(column) {
                        Some(Align::Center) => " align=\"center\"",
                        Some(Align::Right) => " align=\"right\"",
                        Some(Align::Left) => " align=\"left\"",
                        Some(Align::Default) | None => "",
                    };
                    let _ = write!(out, "<{tag}{align}>{}</{tag}>", inline_html(cell));
                }
                out.push_str("</tr>");
            }
            out.push_str("</table>");
        }
        BlockKind::Rule => out.push_str("<hr>"),
    }
}

fn inline_html(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        let mut html = escape(&run.text).replace('\n', "<br>");
        for (on, tag) in [
            (run.style.code, "code"),
            (run.style.italic, "em"),
            (run.style.bold, "strong"),
            (run.style.strike, "s"),
        ] {
            if on {
                html = format!("<{tag}>{html}</{tag}>");
            }
        }
        // Another app may follow the link: only the schemes a preview click opens.
        let link = (run.link.as_deref()).filter(|link| {
            ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| link.starts_with(scheme))
        });
        if let Some(link) = link {
            html = format!("<a href=\"{}\">{html}</a>", escape(link));
        }
        out.push_str(&html);
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `html` in the envelope of Windows' "HTML Format": a header with byte offsets into the whole.
pub fn cf_html(html: &str) -> String {
    const OPEN: &str = "<html><body>\r\n<!--StartFragment-->";
    const CLOSE: &str = "<!--EndFragment-->\r\n</body></html>";
    let header = |start: usize, end: usize, from: usize, to: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\n\
             StartFragment:{from:010}\r\nEndFragment:{to:010}\r\n"
        )
    };
    // The offsets have a fixed width, so the header's length does not depend on them.
    let start = header(0, 0, 0, 0).len();
    let from = start + OPEN.len();
    let to = from + html.len();
    let end = to + CLOSE.len();
    format!("{}{OPEN}{html}{CLOSE}", header(start, end, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_select::{Point, select_all};

    fn at(block: usize, piece: usize, byte: usize) -> Point {
        Point { block, piece, byte }
    }

    fn part(source: &str, anchor: Point, head: Point) -> Copied {
        copy(&Shown::from_text(source), &Selection { anchor, head }).expect("a selection")
    }

    fn all(source: &str) -> Copied {
        let shown = Shown::from_text(source);
        copy(&shown, &select_all(&shown).expect("text")).expect("a selection")
    }

    #[test]
    fn a_whole_note_copies_its_own_markdown() {
        let source = "# Title\n\nSome **bold** and `code`\n\n- one\n  - nested\n- [x] done\n\n\
                      | A | B |\n|---|--:|\n| 1 | 2 |\n\n```rust\nfn a() {}\n```";
        let copied = all(source);
        assert_eq!(copied.text, source);
        assert_eq!(
            copied.html,
            "<h1>Title</h1><p>Some <strong>bold</strong> and <code>code</code></p>\
             <ul><li>one<ul><li>nested</li></ul></li><li>☑ done</li></ul>\
             <table border=\"1\" style=\"border-collapse:collapse\">\
             <tr><th>A</th><th align=\"right\">B</th></tr>\
             <tr><td>1</td><td align=\"right\">2</td></tr></table>\
             <pre><code>fn a() {}</code></pre>"
        );
    }

    #[test]
    fn a_part_keeps_the_marks_of_what_is_selected() {
        let copied = part("Some **bold** text\n", at(0, 0, 2), at(0, 0, 7));
        assert_eq!(copied.text, "me **bo**");
        assert_eq!(copied.html, "<p>me <strong>bo</strong></p>");
        let copied = part(
            "3. three\n4. four\n   - in\n5. five\n",
            at(0, 1, 0),
            at(0, 3, 2),
        );
        assert_eq!(copied.text, "4. four\n   - in\n5. fi");
        let copied = part("# Title\n\nfirst *para*\n", at(0, 0, 3), at(1, 0, 8));
        assert_eq!(copied.text, "# le\n\nfirst *pa*");
    }

    #[test]
    fn a_word_or_a_command_has_no_marks_in_its_text() {
        let copied = part("Run `cargo test` now\n", at(0, 0, 4), at(0, 0, 9));
        assert_eq!(copied.text, "cargo");
        assert_eq!(copied.html, "<p><code>cargo</code></p>");
        assert_eq!(all("```sh\ncargo test\n```\n").text, "cargo test");
        assert_eq!(part("- one\n- two\n", at(0, 0, 0), at(0, 0, 3)).text, "one");
    }

    #[test]
    fn a_diagram_between_two_blocks_comes_along() {
        let source = "a\n\n```mermaid\ngraph TD; A-->B\n```\n\nb";
        assert_eq!(all(source).text, source);
    }

    #[test]
    fn html_is_escaped_and_unsafe_links_are_dropped() {
        let copied = all("a < b & [x](javascript:alert) [y](https://e.com/?a=1&b=2)\n");
        assert_eq!(
            copied.html,
            "<p>a &lt; b &amp; x <a href=\"https://e.com/?a=1&amp;b=2\">y</a></p>"
        );
    }

    #[test]
    fn an_empty_selection_copies_nothing() {
        let shown = Shown::from_text("abc\n");
        assert_eq!(copy(&shown, &Selection::caret(at(0, 0, 1))), None);
    }

    #[test]
    fn the_windows_envelope_points_at_the_bytes_of_the_fragment() {
        let html = "<p>Tiếng Việt</p>";
        let envelope = cf_html(html);
        let offset = |name: &str| -> usize {
            let rest = &envelope[envelope.find(name).unwrap() + name.len()..];
            rest[..10].parse().unwrap()
        };
        assert_eq!(
            &envelope[offset("StartFragment:")..offset("EndFragment:")],
            html
        );
        assert!(envelope[offset("StartHTML:")..].starts_with("<html>"));
        assert_eq!(offset("EndHTML:"), envelope.len());
    }
}
