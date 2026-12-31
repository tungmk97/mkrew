//! Files view rendering: the tree rows and its popovers (the file pane is `file_pane.rs`).

use crate::*;

impl Shell {
    /// The right panel's Files tab (SPEC §12A): search, Ignored, the worktree chooser, a
    /// "New file…" field and the lazy tree with git markers.
    pub(crate) fn render_file_tree(
        &self,
        project_id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let empty = |sentence: &str, detail: Option<String>| {
            message(
                theme,
                None,
                sentence.to_owned().into(),
                detail.map(Into::into),
            )
            .flex_1()
        };
        let Some(view) = self.files.get(&project_id) else {
            return empty("Loading files…", None).into_any_element();
        };
        let ignored_keys = self.keymap.label(Command::ToggleIgnored);
        let showing_ignored = view.show_ignored;
        let ignored_tip = if view.revealing() {
            "Loading git-ignored files: click to hide them"
        } else if showing_ignored {
            "Showing git-ignored files: click to hide them"
        } else {
            "Show git-ignored files"
        };
        let search_keys = self.keymap.label(Command::QuickOpen);
        // A button that opens the palette on its Files scope, framed like the panel's flat
        // fields (ADR 0110). The shortcut is in the tooltip: the narrow panel has no room for it.
        // Its fill is `bg`: a translucent one over the frame is too dark for the label (ADR 0149).
        let search = search_box(
            div()
                .id("files-search-label")
                .truncate()
                .text_size(font_size::BODY)
                .text_color(rgb(theme.text_subtle))
                .child("Search files…"),
            None,
            false,
            theme,
        )
        .id("files-search")
        .flex_1()
        .min_w_0()
        .h(theme::rems_px(theme::CONTROL_HEIGHT))
        .bg(rgb(theme.bg))
        // Over the field's end, beside the eye: nothing moves when it comes and goes.
        .relative()
        .when(view.revealing(), |el| {
            el.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(space::S))
                    .flex()
                    .items_center()
                    .child(orbit_mark(status::now_ms(), theme.status_working)),
            )
        })
        .pressable_on(Look::Chip, theme.bg, theme)
        .tooltip(tooltip(theme, "Find a file of this workspace", search_keys))
        .on_press(
            true,
            cx.listener(|shell, _, window, cx| {
                shell.open_palette_on(palette::Scope::Files, window, cx);
            }),
        );
        // An eye toggle (accent while ignored files show), not a text button: Tern's header
        // holds only the field and icons.
        let ignored = toggle_icon_button(
            "files-ignored",
            if showing_ignored {
                Icon::Eye
            } else {
                Icon::EyeOff
            },
            showing_ignored,
            theme,
        )
        .tooltip(tooltip(theme, ignored_tip, ignored_keys.clone()))
        .on_click(cx.listener(move |shell, _, window, cx| {
            let requests = shell.files_view(project_id).toggle_ignored();
            shell.files_requests(project_id, requests, window, cx);
        }));
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .px(px(space::S))
            .pb(px(space::S))
            .child(search)
            .child(ignored);
        let tree = match view.root() {
            files_view::Listing::Loading => empty("Loading files…", None).into_any_element(),
            files_view::Listing::Failed(error) => {
                empty("Cannot list the files.", Some(error.clone()))
                    .child(
                        button("files-retry", "Retry", theme, true).on_click(cx.listener(
                            move |shell, _, window, cx| shell.refresh_files(project_id, window, cx),
                        )),
                    )
                    .into_any_element()
            }
            files_view::Listing::Loaded(entries) if entries.is_empty() && view.show_ignored => {
                empty("This workspace has no files yet.", None).into_any_element()
            }
            files_view::Listing::Loaded(entries) if entries.is_empty() => {
                empty("No files here yet (ignored files are hidden).", None)
                    .child(
                        button("files-empty-ignored", "Show ignored", theme, true)
                            .tooltip(tooltip(
                                theme,
                                "Show git-ignored files",
                                ignored_keys.clone(),
                            ))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                let requests = shell.files_view(project_id).toggle_ignored();
                                shell.files_requests(project_id, requests, window, cx);
                            })),
                    )
                    .into_any_element()
            }
            files_view::Listing::Loaded(_) => {
                let rows = view.rows();
                let cursor = view.cursor.clone();
                let task = view.worktree_task_id;
                // Only a file of the folder the tree shows is the tree's open file.
                let opened = (self.focused_file(window))
                    .filter(|file| file.task == task)
                    .map(|file| file.path);
                let focused = self.files_focus.is_focused(window);
                let host = self.space_host(window);
                let media_card = (!self.preview_on(host)).then_some(host);
                // A machine's files are on the other computer: no page of this one opens them.
                let open_html = !self.target.is_machine();
                let row_theme = theme.clone();
                uniform_list(
                    "file-tree",
                    rows.len(),
                    cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                        let now = Instant::now();
                        range
                            .filter_map(|index| rows.get(index))
                            .map(|row| {
                                let shown = FileRowState {
                                    cursor: cursor.as_deref(),
                                    opened: opened.as_deref(),
                                    task,
                                    focused,
                                    media_card,
                                    open_html,
                                };
                                let element = file_row(project_id, row, &shown, &row_theme, cx);
                                let files_view::Row::Entry { entry, .. } = row else {
                                    return element;
                                };
                                // A folder it is in was just opened.
                                let fresh = (entry.path.match_indices('/')).any(|(at, _)| {
                                    let folder = ("folder", project_id, &entry.path[..at]);
                                    shell.arrivals.fresh(folder, now)
                                });
                                arrive(
                                    SharedString::from(format!("tree-arrive-{}", entry.path)),
                                    fresh,
                                    div().w_full().child(element),
                                )
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.host_view(self.space_host(window)).files_scroll)
                .flex_1()
                .min_h_0()
                .px(px(space::S))
                .into_any_element()
            }
        };
        div()
            .id("files-tree")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .py(px(space::S))
            .key_context(FILE_TREE_CONTEXT)
            // A scroll or a press (a click, a drag, a menu) ends the hover card.
            .on_scroll_wheel(cx.listener(|shell, _, _, cx| shell.end_media_hover(cx)))
            .capture_any_mouse_down(cx.listener(|shell, _, _, cx| shell.end_media_hover(cx)))
            .track_focus(&self.files_focus)
            .on_key_down(cx.listener(Self::files_key_down))
            // Right click on the header or the blank part of the tree = the folder
            // itself (rows stop the event first).
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |shell, event: &gpui::MouseDownEvent, window, cx| {
                    shell.open_file_menu(
                        project_id,
                        String::new(),
                        true,
                        event.position,
                        window,
                        cx,
                    );
                }),
            )
            .child(header)
            .children(
                self.target_chooser(project_id, view.worktree_task_id, false, theme, cx)
                    .map(|chooser| chooser.px(px(space::S)).pb(px(space::S))),
            )
            .children(self.render_new_entry(project_id, view.worktree_task_id, theme, cx))
            .child(tree)
            .into_any_element()
    }

    /// "New file…" / "New folder…": where it goes, then the name field (Enter creates, Esc
    /// cancels). Shown over the tree of the view it was asked in.
    pub(crate) fn render_new_entry(
        &self,
        project_id: Ulid,
        target: Option<Ulid>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let renaming = self.renaming.as_ref()?;
        let RenameTarget::NewEntry(entry) = &renaming.target else {
            return None;
        };
        if entry.project_id != project_id || entry.target != target {
            return None;
        }
        let kind = if entry.folder { "folder" } else { "file" };
        let place = if entry.dir.is_empty() {
            String::new()
        } else {
            format!(" in {}/", entry.dir)
        };
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .px(px(space::S))
                .pb(px(space::S))
                // Mouse downs stay in the field: the blur would create a half-typed name.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.stop_propagation()),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_muted))
                        .child(format!(
                            "New {kind}{place} · Enter to create, Esc to cancel"
                        )),
                )
                .child(self.render_rename(&renaming.draft, theme, cx)),
        )
    }
}

/// Whether the Docs comment margin shows next to `doc`: with a shown file, and while it is
/// re-read after a change (so an open draft keeps its field).
pub(crate) fn margin_shown(doc: &Doc) -> bool {
    matches!(doc, Doc::Shown(_) | Doc::Loading)
}

/// A file of the Docs list: its name, its folder below, and its open-comment count.
/// What a Files tree row needs to know about the view.
pub(crate) struct FileRowState<'a> {
    /// The tree cursor's path.
    pub(crate) cursor: Option<&'a str>,
    /// The opened file's path.
    pub(crate) opened: Option<&'a str>,
    /// The folder the tree shows: the task worktree, `None` = the project's.
    pub(crate) task: Option<Ulid>,
    /// The tree has the keyboard (the cursor shows a focus ring).
    pub(crate) focused: bool,
    /// A media, Markdown or HTML row shows its hover card, carrying this tree's window (not
    /// while the floating preview is open in it: the card would stand over or fight the preview).
    pub(crate) media_card: Option<HostId>,
    /// An HTML row offers "Open in browser" on hover (not in a machine window).
    pub(crate) open_html: bool,
}

/// Payload of a file tree row dragged onto a pane (ADR 0081): its path relative to the
/// tree's root.
#[derive(Debug, Clone)]
pub(crate) struct DraggedPath {
    pub(crate) project_id: Ulid,
    pub(crate) path: String,
    /// The folder the tree row is of (`FileKey::task`).
    pub(crate) task: Option<Ulid>,
    pub(crate) is_dir: bool,
    pub(crate) name: SharedString,
}

impl DraggedPath {
    /// The file this row opens.
    pub(crate) fn file(&self) -> FileKey {
        FileKey::new(self.path.clone(), self.task)
    }
}

/// The row's own text color; hover lifts it to `text` (`Look::Chip`), a git-changed name
/// keeps its tint on top of it. The opened row and the cursor row are `text`, ignored and
/// dot files `text_subtle`, every other name `text_muted` (SPEC §12A).
fn name_tone(theme: &Theme, lit: bool, dim: bool) -> u32 {
    if lit {
        theme.text
    } else if dim {
        theme.text_subtle
    } else {
        theme.text_muted
    }
}

/// A git marker's color (the name's tint and the row-end dot) and its tooltip, which carries
/// the letter the tree no longer draws.
fn marker_look(marker: GitMarker, theme: &Theme) -> (u32, &'static str) {
    match marker {
        GitMarker::Modified => (theme.git_modified, "Modified (M)"),
        GitMarker::Added => (theme.diff_add_text, "Added (A)"),
        GitMarker::Deleted => (theme.danger_text, "Deleted (D)"),
        GitMarker::Untracked => (theme.diff_add_text, "Untracked (?)"),
    }
}

/// One cell per ancestor level, each one indent wide, with a 1 px `layer[1]` line at the centre
/// of that ancestor's chevron (the chevron sits one row `gap` after the cells, hence the
/// overflowing inner box). The cells are in the flow (a `uniform_list` row has no neighbours to
/// draw a continuous line) and as high as the row, so the line runs over the row's ring
/// without a break.
fn indent_guides(depth: usize, theme: &Theme) -> gpui::Div {
    let line = gpui::rgba(theme.layer[1]);
    let height = theme::rems_px(theme::TREE_ROW_HEIGHT);
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(height)
        .children((0..depth).map(move |_| {
            div()
                .flex_none()
                .w(px(theme::FILE_TREE_INDENT))
                .h(height)
                .child(
                    div()
                        .ml(px(space::S))
                        .w(theme::rems_px(theme::TREE_CHEVRON_SIZE))
                        .h(height)
                        .flex()
                        .justify_center()
                        .child(div().w(px(theme::BORDER_WIDTH)).h(height).bg(line)),
                )
        }))
}

/// One Files tree row (SPEC §12A): a guide per ancestor level, a chevron on folders, an icon
/// by file type, the name, and a 6 px git dot at the end (a folder holding changes has one
/// too). Every row is one body line high (the tree is a uniform list).
pub(crate) fn file_row(
    project_id: Ulid,
    row: &files_view::Row,
    state: &FileRowState<'_>,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let (entry, depth, expanded) = match row {
        files_view::Row::Note { depth, text } => {
            return div()
                .w_full()
                .h(theme::rems_px(theme::TREE_ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(space::S))
                .text_size(font_size::BODY)
                .text_color(rgb(theme.text_muted))
                .child(indent_guides(*depth, theme))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(text.clone()),
                )
                .into_any_element();
        }
        files_view::Row::Entry {
            entry,
            depth,
            expanded,
        } => (entry, *depth, *expanded),
    };
    let at_cursor = state.cursor == Some(entry.path.as_str());
    let opened = state.opened == Some(entry.path.as_str());
    let lit = at_cursor || opened;
    let dim = entry.ignored || entry.name.starts_with('.');
    let chevron = match (entry.is_dir, expanded) {
        (false, _) => None,
        (true, false) => Some(Icon::ChevronRight),
        (true, true) => Some(Icon::ChevronDown),
    };
    let icon = if entry.is_dir {
        Icon::Folder
    } else {
        Icon::for_file(&entry.name)
    };
    let icon_color = match (entry.is_dir, opened) {
        (true, _) => theme.text_subtle,
        (false, true) => theme.accent,
        (false, false) => theme.text_subtle,
    };
    let marker = entry.marker.map(|marker| marker_look(marker, theme));
    // Hovering a media, Markdown or HTML file asks for its read and, after a delay, shows its
    // card (the shell draws it beside the tree).
    let text = media::TextKind::of(&entry.path).filter(|_| !entry.is_dir);
    let media_key = (state.media_card)
        .filter(|_| !entry.is_dir && (media::Kind::of(&entry.path).is_some() || text.is_some()))
        .map(|host| {
            (
                host,
                (project_id, FileKey::new(entry.path.clone(), state.task)),
            )
        });
    let row_id = SharedString::from(format!("file-{}", entry.path));
    let open_html = (state.open_html && text == Some(media::TextKind::Html)).then(|| {
        let (path, task) = (entry.path.clone(), state.task);
        row_action(
            SharedString::from(format!("file-browser-{}", entry.path)),
            icon_svg(Icon::Globe, theme::ICON_SIZE_SMALL, theme.text_muted),
            theme,
        )
        .opacity(opacity::HIDDEN)
        .group_hover(row_id.clone(), |style| style.opacity(opacity::FULL))
        .tooltip(tooltip(
            theme,
            mkrew_ui::os_text!("Open in Mkrew browser", "Open in your browser"),
            "",
        ))
        .on_click(cx.listener(move |shell, _, window, cx| {
            // Not a click on the row (which opens the source).
            cx.stop_propagation();
            shell.open_html_page(project_id, task, &path, window, cx);
        }))
    });
    let path = entry.path.clone();
    let style = PopupStyle::of(theme);
    let accent = theme.accent;
    let (menu_path, is_dir) = (entry.path.clone(), entry.is_dir);
    // The border is always there (so rows never shift); it only shows as the focus ring.
    let ring: gpui::Hsla = if at_cursor && state.focused {
        rgb(theme.pane_focus_stripe).into()
    } else {
        gpui::transparent_black()
    };
    div()
        .id(row_id.clone())
        .group(row_id)
        .w_full()
        .h(theme::rems_px(theme::TREE_ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(px(space::S))
        .pr(px(space::S))
        .rounded(px(radius::CHIP))
        .border(px(theme::BORDER_WIDTH))
        .border_color(ring)
        .text_size(font_size::BODY)
        .text_color(rgb(name_tone(theme, lit, dim)))
        // The cursor row without the opened tint is a plain hover fill; focus adds the ring.
        .when(at_cursor && !opened, |el| el.bg(gpui::rgba(theme.layer[0])))
        .map(|el| with_pick(el, opened, theme))
        .pressable_unless(lit, Look::Chip, theme)
        .when(at_cursor || media_key.is_some(), |el| {
            el.relative()
                .child(record_bounds(Anchor::FileRow(entry.path.clone()), cx))
        })
        .child(indent_guides(depth, theme))
        .child(
            div()
                .flex_none()
                .w(theme::rems_px(theme::TREE_CHEVRON_SIZE))
                .children(
                    chevron.map(|icon| icon_svg(icon, theme::TREE_CHEVRON_SIZE, theme.subtle)),
                ),
        )
        .child(icon_svg(icon, theme::TREE_ICON_SIZE, icon_color))
        .child(
            div()
                .id(SharedString::from(format!("file-name-{}", entry.path)))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                // Inherits the row's color (so hover can lift it); a changed name keeps its tint
                // and says its git status like the dot does.
                .when_some(marker, |el, (color, what)| {
                    let el = el.text_color(rgb(color));
                    // A media row's card says the status beside the tree; a tooltip at the
                    // pointer would cover the row again.
                    if media_key.is_some() {
                        el
                    } else {
                        el.tooltip(tooltip(theme, what, ""))
                    }
                })
                .when_some(media_key.clone(), |el, (host, key)| {
                    let git = marker.map(|(_, what)| SharedString::from(what.to_string()));
                    el.on_hover(cx.listener(move |shell, hovered: &bool, window, cx| {
                        shell.hover_media(host, key.clone(), git.clone(), *hovered, window, cx);
                    }))
                })
                .when(opened, |el| el.font_weight(FontWeight(weight::MEDIUM)))
                .child(entry.name.clone()),
        )
        .children(open_html)
        .children(marker.map(|(color, what)| {
            div()
                .id(SharedString::from(format!("file-marker-{}", entry.path)))
                .flex_none()
                .size(px(theme::FILE_CHANGES_DOT_SIZE))
                .rounded_full()
                .bg(rgb(color))
                .tooltip(tooltip(theme, what, ""))
        }))
        .when(entry.is_dir && entry.has_changes, |el| {
            el.child(
                div()
                    .id(SharedString::from(format!("file-changes-{}", entry.path)))
                    .flex_none()
                    .size(px(theme::FILE_CHANGES_DOT_SIZE))
                    .rounded_full()
                    .bg(rgb(theme.git_modified))
                    .tooltip(tooltip(theme, "Contains changes", "")),
            )
        })
        .on_drag(
            DraggedPath {
                project_id,
                path: entry.path.clone(),
                task: state.task,
                is_dir: entry.is_dir,
                name: entry.name.clone().into(),
            },
            move |dragged, offset, _, cx| {
                cx.new(|_| DragChip {
                    style: style.clone(),
                    accent,
                    title: dragged.name.clone(),
                    offset,
                })
            },
        )
        .on_press(
            true,
            cx.listener(move |shell, event: &gpui::ClickEvent, window, cx| {
                let double = event.click_count() >= 2;
                shell.click_file(project_id, &path, double, window, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |shell, event: &gpui::MouseDownEvent, window, cx| {
                shell.open_file_menu(
                    project_id,
                    menu_path.clone(),
                    is_dir,
                    event.position,
                    window,
                    cx,
                );
                cx.stop_propagation();
            }),
        )
        .into_any_element()
}

/// A file size for people: bytes, KB or MB (1024-based, one decimal).
pub(crate) fn size_label(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let bytes_f = bytes as f64;
    if bytes == 1 {
        "1 byte".to_owned()
    } else if bytes_f < KB {
        format!("{bytes} bytes")
    } else if bytes_f < KB * KB {
        format!("{:.1} KB", bytes_f / KB)
    } else {
        format!("{:.1} MB", bytes_f / (KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_three_tiers_and_a_lit_row_reads_at_full_strength() {
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(name_tone(&theme, false, false), theme.text_muted);
            assert_eq!(name_tone(&theme, false, true), theme.text_subtle);
            assert_eq!(name_tone(&theme, true, false), theme.text);
            assert_eq!(
                name_tone(&theme, true, true),
                theme.text,
                "an opened dot file"
            );
        }
    }
}
