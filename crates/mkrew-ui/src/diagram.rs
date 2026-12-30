//! Diagrams of the Docs preview (SPEC §12, ADR 0021): ```mermaid blocks drawn to SVG by
//! `mermaid-rs-renderer` (pure Rust, no browser) and an agent's own ```svg blocks, in the
//! theme's colors, both appearances at once, shown with `gpui::img`. Mermaid is slow the first
//! time (it loads the system fonts): run it off the UI thread.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use gpui::{Image, ImageFormat};
use mermaid_rs_renderer::ir::DiagramKind;
use mermaid_rs_renderer::{
    LayoutConfig, compute_layout, measure_svg_dimensions, parse_mermaid_strict, render_svg,
};

use crate::theme::{self, Theme, hex};

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub light: Arc<Image>,
    pub dark: Arc<Image>,
    /// Natural size, in px.
    pub width: f32,
    pub height: f32,
}

impl Diagram {
    /// The drawing for `theme`'s appearance.
    pub fn image(&self, theme: &Theme) -> Arc<Image> {
        Arc::clone(if theme.dark { &self.dark } else { &self.light })
    }
}

/// Draws `source`; `Err` says why it cannot be drawn (shown above its source).
pub fn render(source: &str) -> Result<Diagram, String> {
    // The renderer panics on some half-typed sources (e.g. `A[/]`); this runs on a gpui
    // background thread, where a panic aborts the whole UI.
    std::panic::catch_unwind(AssertUnwindSafe(|| draw(source)))
        .unwrap_or_else(|_| Err("the diagram renderer crashed on this source".to_owned()))
}

/// The largest SVG drawn, in square px: gpui draws it at twice its size, 4 bytes a pixel.
const MAX_SVG_AREA: f32 = 4_000_000.0;

/// Draws an agent's SVG `source`; `Err` says why it is not drawn (shown above its source).
pub fn svg(source: &str) -> Result<Diagram, String> {
    let (light, width, height) = themed_svg(source, &Theme::light())?;
    let (dark, ..) = themed_svg(source, &Theme::dark())?;
    Ok(Diagram {
        light,
        dark,
        width,
        height,
    })
}

/// `source` in `theme`'s colors and its size, refused when it is broken, too large or links to
/// anything outside itself.
fn themed_svg(source: &str, theme: &Theme) -> Result<(Arc<Image>, f32, f32), String> {
    let mut svg = resolve_vars(source.trim(), theme);
    let (at, missing) = {
        let doc = usvg::roxmltree::Document::parse(&svg).map_err(|error| error.to_string())?;
        // usvg opens an `href` that is no data URL as a file path, so none may reach it.
        let outside = (doc.descendants())
            .filter(|node| matches!(node.tag_name().name(), "image" | "feImage"))
            .flat_map(|node| node.attributes())
            .any(|attr| attr.name() == "href" && !is_data_url(attr.value()));
        if outside {
            return Err("it links to a picture outside the SVG".to_owned());
        }
        let root = doc.root_element();
        let mut missing = String::new();
        if root.tag_name().namespace().is_none() {
            missing.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
        }
        for (name, value) in [
            // What `currentColor` reads.
            ("color", theme::hex(theme.text)),
            ("font-family", theme::DIAGRAM_FONT.to_owned()),
        ] {
            if !root.has_attribute(name) {
                missing.push_str(&format!(" {name}=\"{value}\""));
            }
        }
        // Right after the root's tag name.
        let start = root.range().start;
        let name = svg[start..].find(|c: char| c.is_whitespace() || matches!(c, '>' | '/'));
        (start + name.unwrap_or(0), missing)
    };
    svg.insert_str(at, &missing);
    let size = usvg::Tree::from_str(&svg, &usvg::Options::default())
        .map_err(|error| error.to_string())?
        .size();
    if size.width() * size.height() > MAX_SVG_AREA {
        return Err(format!(
            "it is too large ({} × {} px)",
            size.width(),
            size.height()
        ));
    }
    let image = Image::from_bytes(ImageFormat::Svg, svg.into_bytes());
    Ok((Arc::new(image), size.width(), size.height()))
}

/// A data URL as usvg reads it: without a comma before the fragment it is a path to usvg.
fn is_data_url(href: &str) -> bool {
    (href.strip_prefix("data:"))
        .and_then(|rest| rest.split('#').next())
        .is_some_and(|rest| rest.contains(','))
}

/// `source` with every CSS `var(--name, fallback)` as a color: usvg knows no variables. An
/// unknown name takes its fallback, else the text color.
fn resolve_vars(source: &str, theme: &Theme) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("var(") {
        let args = &rest[at + "var(".len()..];
        let Some(end) = closing_bracket(args) else {
            break;
        };
        out.push_str(&rest[..at]);
        rest = &args[end + 1..];
        let mut args = &args[..end];
        // A loop, not recursion: an agent's text decides how deep fallbacks nest.
        loop {
            let (name, fallback) = match args.split_once(',') {
                Some((name, fallback)) => (name.trim(), Some(fallback.trim())),
                None => (args.trim(), None),
            };
            if let Some(color) = variable(name, theme) {
                out.push_str(&theme::hex(color));
                break;
            }
            let Some(fallback) = fallback else {
                out.push_str(&theme::hex(theme.text));
                break;
            };
            match (fallback.strip_prefix("var(")).and_then(|inner| inner.strip_suffix(')')) {
                Some(inner) => args = inner,
                None => {
                    out.push_str(fallback);
                    break;
                }
            }
        }
    }
    out.push_str(rest);
    out
}

/// Where the bracket opened before `text` closes.
fn closing_bracket(text: &str) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(at),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The color variables omp tells agents to use in an SVG.
fn variable(name: &str, theme: &Theme) -> Option<u32> {
    Some(match name.strip_prefix("--")? {
        "fg" => theme.text,
        "muted" => theme.text_muted,
        "border" => theme.border,
        "surface" => theme.surface_raised,
        "accent" => theme.accent,
        "success" => theme.success_text,
        "warning" => theme.status_needs_input,
        "error" => theme.danger_text,
        series => {
            let number: usize = series.strip_prefix('c')?.parse().ok()?;
            token_color(theme, number.checked_sub(1)?)
        }
    })
}

fn draw(source: &str) -> Result<Diagram, String> {
    let parsed = parse_mermaid_strict(source).map_err(|error| error.to_string())?;
    let config = LayoutConfig::default();
    // One layout per appearance: some layouts (pie, journey, mindmap) bake the theme's
    // colors in.
    let draw = |theme: &Theme| {
        let colors = colors(theme, parsed.graph.kind);
        let layout = compute_layout(&parsed.graph, &colors, &config);
        let size = measure_svg_dimensions(&layout, &config, None);
        let svg = render_svg(&layout, &colors, &config);
        (
            Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())),
            size,
        )
    };
    let (light, light_size) = draw(&Theme::light());
    let (dark, dark_size) = draw(&Theme::dark());
    // Both share fonts and sizes, so the sizes match; the larger one never clips either.
    Ok(Diagram {
        light,
        dark,
        width: light_size.width.max(dark_size.width),
        height: light_size.height.max(dark_size.height),
    })
}

/// The renderer's theme in Mkrew's tokens (SPEC §14) for a `kind` diagram.
fn colors(theme: &Theme, kind: DiagramKind) -> mermaid_rs_renderer::Theme {
    mermaid_rs_renderer::Theme {
        font_family: theme::DIAGRAM_FONT.to_owned(),
        font_size: theme::doc::BODY,
        background: hex(theme.surface),
        primary_color: hex(theme.surface_raised),
        primary_text_color: hex(theme.text),
        primary_border_color: hex(theme.text_muted),
        line_color: hex(theme.text_muted),
        secondary_color: hex(theme.surface_raised),
        tertiary_color: hex(theme.surface),
        // Pie labels of thin slices sit outside the pie on this box, in the slice-label color
        // (`surface`), so the box takes the text color there.
        edge_label_background: hex(if kind == DiagramKind::Pie {
            theme.text
        } else {
            theme.surface
        }),
        cluster_background: hex(theme.bg),
        cluster_border: hex(theme.border),
        text_color: hex(theme.text),
        sequence_actor_fill: hex(theme.surface_raised),
        sequence_actor_border: hex(theme.text_muted),
        sequence_actor_line: hex(theme.text_muted),
        sequence_note_fill: hex(theme.terminal_match_bg),
        sequence_note_border: hex(theme.status_needs_input),
        sequence_activation_fill: hex(theme.surface_raised),
        sequence_activation_border: hex(theme.text_muted),
        pie_title_text_color: hex(theme.text),
        // Workspace colors stand out (≥ 3:1) from every surface, so surface-colored labels read
        // on them in both appearances.
        pie_colors: std::array::from_fn(|index| hex(token_color(theme, index))),
        pie_section_text_color: hex(theme.surface),
        pie_legend_text_color: hex(theme.text),
        pie_stroke_color: hex(theme.surface),
        pie_outer_stroke_color: hex(theme.border),
        pie_opacity: 1.0,
        git_colors: std::array::from_fn(|index| hex(token_color(theme, index))),
        git_inv_colors: std::array::from_fn(|_| hex(theme.surface)),
        git_branch_label_colors: std::array::from_fn(|_| hex(theme.surface)),
        git_commit_label_color: hex(theme.text),
        git_commit_label_background: hex(theme.surface_raised),
        git_tag_label_color: hex(theme.text),
        git_tag_label_background: hex(theme.surface_raised),
        git_tag_label_border: hex(theme.border),
        ..mermaid_rs_renderer::Theme::modern()
    }
}

/// The `index`th series color: the workspace colors, repeated.
fn token_color(theme: &Theme, index: usize) -> u32 {
    theme.workspace_colors[index % theme.workspace_colors.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flowcharts_draw_in_both_appearances_and_bad_sources_say_why() {
        let drawn = render("flowchart LR\n  A[Plan] --> B{Review}\n  B -->|ok| C[Ship]\n").unwrap();
        assert!(drawn.width > 0.0 && drawn.height > 0.0);
        let svg = |image: &Arc<Image>| String::from_utf8(image.bytes.clone()).unwrap();
        let surface = |theme: Theme| format!("#{:06X}", theme.surface);
        assert!(svg(&drawn.dark).contains(&surface(Theme::dark())));
        assert!(svg(&drawn.light).contains(&surface(Theme::light())));
        assert_ne!(drawn.dark, drawn.light);
        let bad = render("flowchart LR\n  A -->").unwrap_err();
        assert!(bad.contains("A -->"), "{bad}");
    }

    fn drawn_text(image: &Arc<Image>) -> String {
        String::from_utf8(image.bytes.clone()).unwrap()
    }

    #[test]
    fn an_svg_takes_the_colors_of_each_appearance() {
        let drawn = svg(concat!(
            r#"<svg viewBox="0 0 200 100"><rect width="9" height="9" fill="var(--accent)"/>"#,
            r#"<path d="M0 0L9 9" stroke="currentColor" style="fill:var( --c2 , red)"/>"#,
            r#"<text fill="var(--nope, var(--other, #123456))">a</text></svg>"#,
        ))
        .unwrap();
        assert_eq!((drawn.width, drawn.height), (200.0, 100.0));
        for (image, theme) in [(&drawn.dark, Theme::dark()), (&drawn.light, Theme::light())] {
            let text = drawn_text(image);
            assert!(text.contains(&format!("fill=\"{}\"", hex(theme.accent))));
            assert!(text.contains(&format!("fill:{}", hex(theme.workspace_colors[1]))));
            assert!(text.contains("fill=\"#123456\""), "{text}");
            // What `currentColor` reads.
            assert!(text.contains(&format!(" color=\"{}\"", hex(theme.text))));
            assert!(!text.contains("var("), "{text}");
        }
    }

    #[test]
    fn an_svg_keeps_its_own_root_attributes() {
        let source =
            r##"<svg xmlns="http://www.w3.org/2000/svg" color="#010203" width="20" height="10"/>"##;
        let text = drawn_text(&svg(source).unwrap().dark);
        assert_eq!(text.matches("xmlns=").count(), 1, "{text}");
        assert_eq!(text.matches("color=").count(), 1, "{text}");
    }

    #[test]
    fn an_svg_never_reads_a_file_or_the_network() {
        for href in [
            "C:/secret.png",
            "../a.png",
            "https://x.test/a.png",
            "&#67;:/a.png",
            // Without a comma these are no data URLs: usvg would open them as paths.
            "data:/../secret.png",
            "data:/../secret.png#,",
        ] {
            for tag in ["image", "feImage"] {
                let source = format!(r#"<svg viewBox="0 0 9 9"><{tag} href="{href}"/></svg>"#);
                let why = svg(&source).unwrap_err();
                assert!(why.contains("outside"), "{tag} {href}: {why}");
            }
        }
        let inline = r#"<svg viewBox="0 0 9 9"><image href="data:image/png;base64,AA=="/></svg>"#;
        assert!(svg(inline).is_ok());
    }

    #[test]
    fn broken_and_huge_svgs_say_why() {
        assert!(svg("<svg viewBox=\"0 0 9 9\"><g></svg>").is_err());
        assert!(svg("<p>not a picture</p>").is_err());
        let huge = svg(r#"<svg width="90000" height="90000"/>"#).unwrap_err();
        assert!(huge.contains("large"), "{huge}");
        // Unclosed and deeply nested variables neither hang nor crash.
        assert!(svg("<svg viewBox=\"0 0 9 9\"><g fill=\"var(--a\"/></svg>").is_ok());
        let deep = format!("{}red{}", "var(--x,".repeat(50_000), ")".repeat(50_000));
        assert!(
            svg(&format!(
                "<svg viewBox=\"0 0 9 9\"><g fill=\"{deep}\"/></svg>"
            ))
            .is_ok()
        );
    }

    #[test]
    fn renderer_crashes_become_a_reason() {
        let crashed = render("flowchart LR\nA[/]\n").unwrap_err();
        assert!(crashed.contains("crashed"), "{crashed}");
    }

    #[test]
    fn pie_labels_read_on_every_slice_and_outside_in_both_appearances() {
        for theme in [Theme::dark(), Theme::light()] {
            let colors = colors(&theme, DiagramKind::Pie);
            let label = parse(&colors.pie_section_text_color);
            for fill in colors
                .pie_colors
                .iter()
                .chain([&colors.edge_label_background])
            {
                let ratio = theme::contrast(label, parse(fill));
                assert!(ratio >= 3.0, "{fill} vs label: {ratio}");
            }
        }
        // A 3 % slice has its label outside, on the label box.
        let drawn = render("pie\n  \"A\": 95\n  \"B\": 3\n").unwrap();
        let svg = |image: &Arc<Image>| String::from_utf8(image.bytes.clone()).unwrap();
        for (image, theme) in [(&drawn.dark, Theme::dark()), (&drawn.light, Theme::light())] {
            let svg = svg(image);
            let first = format!("#{:06X}", theme.workspace_colors[0]);
            assert!(svg.contains(&first), "slices in this appearance's colors");
            let label_box = format!("ry=\"2\" fill=\"#{:06X}\" stroke=\"none\"", theme.text);
            assert!(svg.contains(&label_box), "outside label box");
        }
    }

    fn parse(hex: &str) -> u32 {
        u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap()
    }
}
