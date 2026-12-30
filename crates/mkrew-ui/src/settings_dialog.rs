//! The Settings dialog (SPEC §20.0, §13, ADR 0073): pages of `settings.toml` rows built from
//! `mkrew_core::settings_fields::SETTINGS`, and a Keyboard page of every command. Pure: the
//! shell turns an [`Effect`] into a file write and feeds the result back.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use gpui::{Keystroke, SharedString};
use mkrew_core::prompt::PromptLibrary;
use mkrew_core::settings::Settings;
use mkrew_core::settings_fields::{Kind, Page, SETTINGS, Setting};

use crate::editor::Motion;
use crate::icons::Icon;
use crate::keymap::{Command, Keymap, KeymapError, Os, keys_label};
use crate::machines::{Field, Invalid, Machine};
use crate::palette::{self, match_ranges};
use crate::prompts_page::{PromptAction, PromptsPage, Spot, Written};
use crate::task_dialog::{DialogKey, dialog_key};
use crate::text_box::Input;
use crate::theme_catalog::{CatalogTheme, Origin, ThemeCatalog};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Settings(Page),
    Keyboard,
    Machines,
    PullRequests,
    Prompts,
}

/// The page list, by overline (spec 6.1): the single order of the navigation.
pub const NAV: [(&str, &[Tab]); 3] = [
    (
        "App",
        &[
            Tab::Settings(Page::General),
            Tab::Settings(Page::Appearance),
            Tab::Settings(Page::Notifications),
            Tab::Settings(Page::Voice),
            Tab::Settings(Page::Features),
        ],
    ),
    (
        "Integrations",
        &[
            Tab::Settings(Page::Jira),
            Tab::Settings(Page::Phone),
            Tab::Machines,
            Tab::PullRequests,
        ],
    ),
    ("Input", &[Tab::Keyboard, Tab::Prompts]),
];

/// Where the limits chip opens Settings: the first page of the Integrations group.
pub const INTEGRATIONS_TAB: Tab = Tab::Settings(Page::Jira);

impl Tab {
    pub fn all() -> Vec<Tab> {
        NAV.iter()
            .flat_map(|(_, tabs)| tabs.iter().copied())
            .collect()
    }

    pub fn title(self) -> &'static str {
        match self {
            Tab::Settings(page) => page.title(),
            Tab::Keyboard => "Keyboard",
            Tab::Machines => "Machines",
            Tab::PullRequests => "Pull requests",
            Tab::Prompts => "Prompts",
        }
    }

    /// The page's icon in the navigation (Lucide, 14 px). Every page has its own.
    pub fn icon(self) -> Icon {
        match self {
            Tab::Settings(Page::General) => Icon::Settings,
            Tab::Settings(Page::Appearance) => Icon::SunMoon,
            Tab::Settings(Page::Notifications) => Icon::Bell,
            Tab::Settings(Page::Voice) => Icon::MessageSquare,
            Tab::Settings(Page::Features) => Icon::Sparkles,
            Tab::Settings(Page::Jira) => Icon::SquareKanban,
            Tab::Settings(Page::Phone) => Icon::Smartphone,
            Tab::Machines => Icon::Server,
            Tab::PullRequests => Icon::GitPullRequest,
            Tab::Keyboard => Icon::CornerDownLeft,
            Tab::Prompts => Icon::Library,
        }
    }

    /// One sentence under the page title: what the page is for.
    pub fn lead(self) -> &'static str {
        match self {
            Tab::Settings(Page::General) => {
                "Windows, terminals, workspaces and how Mkrew behaves on this computer."
            }
            Tab::Settings(Page::Appearance) => "Theme, fonts, and how documents and diffs look.",
            Tab::Settings(Page::Notifications) => {
                "Choose when Mkrew alerts you and where the alerts go."
            }
            Tab::Settings(Page::Voice) => {
                "Dictate into any field and choose how your speech is recorded and transcribed."
            }
            Tab::Settings(Page::Features) => {
                "Panels and session behavior you can switch on or off."
            }
            Tab::Settings(Page::Jira) => {
                "Connect your Jira site and choose which issues the board shows."
            }
            Tab::Settings(Page::Phone) => "Let your phone reach Mkrew over your private network.",
            Tab::Machines => "Other computers whose agents you manage from this window.",
            Tab::PullRequests => "Accounts of GitHub and GitLab whose pull requests Mkrew shows.",
            Tab::Keyboard => "Every command and its shortcut; select one to record a new key.",
            Tab::Prompts => "Reusable prompts you can insert into the composer and tasks.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Setting(&'static Setting),
    Binding(Command),
}

impl Row {
    /// Key of the row's error.
    pub fn id(&self) -> String {
        match self {
            Row::Setting(setting) => setting.id(),
            Row::Binding(command) => command.name(),
        }
    }

    /// A click on the row only moves the keyboard to it: a text row waits for typing, a choice
    /// row changes through its own segments (Enter / Space cycle it).
    fn click_focuses_only(&self) -> bool {
        matches!(
            self,
            Row::Setting(s) if matches!(s.kind, Kind::Text | Kind::Number | Kind::Choice(_))
        )
    }
}

/// Whether `keystroke` may become `command`'s binding. A command that works everywhere would
/// take a plain key (Enter, Tab, a letter) from the terminal and every text field, so it needs
/// Ctrl, Alt or Win (⌃ ⌥ ⌘ on macOS), or a function key; a command of one view (Git, Files,
/// Board, Docs) takes any key, like its defaults.
fn bindable(command: Command, keystroke: &Keystroke) -> bool {
    let m = keystroke.modifiers;
    let function = keystroke
        .key
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=24).contains(&n));
    m.control
        || m.alt
        || m.platform
        || function
        || command
            .context()
            .is_some_and(|context| !context.contains("Terminal"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The page list on the left.
    Tabs,
    /// The search box at the top of the page list.
    Find,
    /// The Keyboard page's search box.
    Search,
    Row(usize),
    /// A field of the Machines page's Add form.
    Add(Field),
    /// A spot of the Prompts page.
    Prompts(Spot),
    /// A card of the theme gallery (Appearance); the whole gallery is one Tab stop and the
    /// arrow keys move between its cards.
    Gallery(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListPick {
    pub setting: &'static Setting,
    pub query: Input,
    pub selected: usize,
}

/// What a gallery card says besides its name (spec 3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    /// The kept theme of the dark slot.
    DarkMode,
    /// The kept theme of the light slot.
    LightMode,
    /// A theme file.
    File,
    /// A theme file that breaks a contrast rule.
    LowContrast,
}

impl Badge {
    pub fn label(self) -> &'static str {
        match self {
            Badge::DarkMode => "Dark mode",
            Badge::LightMode => "Light mode",
            Badge::File => "File",
            Badge::LowContrast => "Low contrast",
        }
    }
}

/// What the shell does after a key or click.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    None,
    Close,
    Write {
        setting: &'static Setting,
        text: String,
    },
    /// `None` keys: back to the default.
    Bind {
        command: Command,
        keys: Option<String>,
    },
    /// Save in the Add form: the shell adds it to the machine list and answers with
    /// [`SettingsDialog::close_add`] or [`SettingsDialog::add_refused`].
    AddMachine(Machine),
    /// A Prompts page action the shell runs: file reads and writes, the questions.
    Prompts(PromptAction),
    /// A gallery card was kept: the shell saves `name` to the slot of its own appearance
    /// (`dark_theme` or `light_theme`) and shows the kept theme of the slot shown.
    KeepTheme {
        name: SharedString,
        dark: bool,
    },
}

/// The Machines page's "Add machine…" fields (spec §6.2).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AddForm {
    pub name: Input,
    pub host: Input,
    pub mk: Input,
    /// Why the last Save was refused, shown under that field.
    pub invalid: Option<Invalid>,
}

impl AddForm {
    pub fn input(&self, field: Field) -> &Input {
        match field {
            Field::Name => &self.name,
            Field::Host => &self.host,
            Field::Mk => &self.mk,
        }
    }

    pub fn input_mut(&mut self, field: Field) -> &mut Input {
        match field {
            Field::Name => &mut self.name,
            Field::Host => &mut self.host,
            Field::Mk => &mut self.mk,
        }
    }

    fn machine(&self) -> Machine {
        Machine {
            name: self.name.to_string(),
            host: self.host.to_string(),
            mk: Some(self.mk.to_string()).filter(|mk| !mk.trim().is_empty()),
        }
    }
}

/// A setting that matches the global search.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub setting: &'static Setting,
    /// The best of the label, help, key and page scores (always above zero).
    pub score: i64,
    /// Byte ranges of the label the query matched (accented in the row).
    pub label_ranges: Vec<Range<usize>>,
}

/// Every visible setting whose label, help, `section.key` or page name `palette::fuzzy` scores
/// above zero for `query`, best first (ties keep the table order). Hidden settings never match.
pub fn search(query: &str) -> Vec<Hit> {
    let mut hits: Vec<Hit> = SETTINGS
        .iter()
        .filter(|setting| !setting.hidden)
        .filter_map(|setting| {
            let scores = [
                palette::fuzzy(query, setting.label),
                palette::fuzzy(query, setting.help),
                palette::fuzzy(query, &setting.id()),
                palette::fuzzy(query, setting.page.title()),
            ];
            let label_ranges = scores[0]
                .as_ref()
                .map(|(_, at)| match_ranges(setting.label, at))
                .unwrap_or_default();
            let score = scores
                .iter()
                .flatten()
                .map(|(score, _)| *score)
                .max()
                .filter(|score| *score > 0)?;
            Some(Hit {
                setting,
                score,
                label_ranges,
            })
        })
        .collect();
    // A label match always ranks above a help-only match; the best score orders within each.
    hits.sort_by(|a, b| {
        let (a_label, b_label) = (!a.label_ranges.is_empty(), !b.label_ranges.is_empty());
        b_label.cmp(&a_label).then(b.score.cmp(&a.score))
    });
    hits
}

/// One card of a page: its overline title and its rows with their index in `rows()`.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub title: &'static str,
    pub rows: Vec<(usize, Row)>,
}

/// `rows` as cards: consecutive settings of one group share a card. A shortcut, and every
/// search result (`searching`), is a card of its own with an empty title.
pub fn grouped(rows: &[Row], searching: bool) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (index, row) in rows.iter().copied().enumerate() {
        match row {
            Row::Setting(setting) if !searching => match groups.last_mut() {
                Some(last) if last.title == setting.group => last.rows.push((index, row)),
                _ => groups.push(Group {
                    title: setting.group,
                    rows: vec![(index, row)],
                }),
            },
            _ => groups.push(Group {
                title: "",
                rows: vec![(index, row)],
            }),
        }
    }
    groups
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsDialog {
    pub tab: Tab,
    pub focus: Focus,
    /// `Err`: the file does not parse; the settings pages are read-only.
    pub settings: Result<Settings, String>,
    /// Installed font families, for the font pick.
    pub fonts: Vec<String>,
    /// The focused text or number row's text while it has the keyboard.
    pub draft: Option<(&'static Setting, Input)>,
    /// Per row id: why its last write failed.
    pub errors: HashMap<String, String>,
    pub search: Input,
    /// The global search over every page (Ctrl+F).
    pub find: Input,
    /// The last search, keyed by its query text (see [`SettingsDialog::hits`]).
    hit_cache: RefCell<Option<(String, Rc<Vec<Hit>>)>>,
    /// The command waiting for its new keystroke.
    pub capture: Option<Command>,
    pub list_pick: Option<ListPick>,
    /// The open Add form of the Machines page.
    pub add: Option<AddForm>,
    /// The Prompts page (spec 2026-11-04 section 7.2); its draft outlives a switch of page.
    pub prompts: PromptsPage,
    /// The themes the slot lists pick from (ADR 0101); the shell hands over every new
    /// catalog with [`SettingsDialog::set_catalog`].
    pub catalog: ThemeCatalog,
    /// The gallery card the keyboard was last on (its Tab stop returns there).
    gallery_at: usize,
    /// The card under the pointer, and the counter that tells a late timer its hover is
    /// stale.
    hovered: Option<SharedString>,
    hover_serial: u64,
    /// The theme the whole app shows now instead of the kept one (`None`: the kept one): set
    /// by a hover that lasted the preview delay or by the keyboard on a card. The shell draws
    /// it; nothing is written.
    previewing: Option<SharedString>,
}

impl SettingsDialog {
    pub fn new(settings: Result<Settings, String>, fonts: Vec<String>) -> Self {
        Self {
            tab: Tab::Settings(Page::General),
            focus: Focus::Tabs,
            settings,
            fonts,
            draft: None,
            errors: HashMap::new(),
            search: Input::default(),
            find: Input::default(),
            hit_cache: RefCell::new(None),
            capture: None,
            list_pick: None,
            add: None,
            prompts: PromptsPage::default(),
            catalog: ThemeCatalog::builtin(),
            gallery_at: 0,
            hovered: None,
            hover_serial: 0,
            previewing: None,
        }
    }

    pub fn read_only(&self) -> bool {
        self.settings.is_err()
    }

    /// A rebuilt catalog (the themes folder changed): a hover or a preview of a card that is
    /// gone ends, and the keyboard stays on a card that exists.
    pub fn set_catalog(&mut self, catalog: ThemeCatalog) {
        // The keyboard follows its card by name: a file added or removed shifts the indexes.
        // `gallery_at` is the card the keyboard is on, or last was on.
        let kept = self
            .gallery_cards()
            .get(self.gallery_at)
            .map(|card| card.name.clone());
        let focused = self.focused_card().map(|card| card.name.clone());
        let keyboard_previews = focused.is_some() && self.previewing == focused;
        self.catalog = catalog;
        let cards = self.gallery_cards();
        let last = cards.len() - 1;
        let found = kept.and_then(|name| cards.iter().position(|card| card.name == name));
        self.gallery_at = found.unwrap_or(self.gallery_at.min(last));
        if matches!(self.focus, Focus::Gallery(_)) {
            self.focus = Focus::Gallery(self.gallery_at);
        }
        let gone = |name: &Option<SharedString>| {
            name.as_ref()
                .is_some_and(|name| self.catalog.find(name).is_none())
        };
        let (hover_gone, preview_gone) = (gone(&self.hovered), gone(&self.previewing));
        if hover_gone {
            self.hovered = None;
        }
        if preview_gone {
            self.previewing = None;
        }
        if keyboard_previews {
            self.previewing = self.focus_preview();
        }
    }

    /// The Appearance page with no query draws the gallery above its cards.
    pub fn gallery_shown(&self) -> bool {
        self.tab == Tab::Settings(Page::Appearance) && !self.searching()
    }

    /// The cards the keyboard visits, in reading order: the dark group, then the light group
    /// (an error card is not one of them).
    pub fn gallery_cards(&self) -> Vec<&CatalogTheme> {
        (self.catalog.group(true))
            .chain(self.catalog.group(false))
            .collect()
    }

    /// The card the keyboard is on.
    pub fn focused_card(&self) -> Option<&CatalogTheme> {
        let Focus::Gallery(at) = self.focus else {
            return None;
        };
        (self.catalog.group(true))
            .chain(self.catalog.group(false))
            .nth(at)
    }

    /// The badges of `card` (`shown` is the dark and light theme names on screen, read once per
    /// render): its slots first, then its origin and its contrast.
    pub fn card_badges(
        card: &CatalogTheme,
        (dark, light): (&str, &str),
    ) -> impl Iterator<Item = Badge> + Clone {
        [
            (*card.name == *dark).then_some(Badge::DarkMode),
            (*card.name == *light).then_some(Badge::LightMode),
            matches!(card.origin, Origin::File(_)).then_some(Badge::File),
            (!card.problems.is_empty()).then_some(Badge::LowContrast),
        ]
        .into_iter()
        .flatten()
    }

    /// The theme the app should show now instead of the kept one (only while the gallery is
    /// drawn).
    pub fn previewing(&self) -> Option<&SharedString> {
        self.previewing.as_ref().filter(|_| self.gallery_shown())
    }

    /// The pointer entered card `name`; the shell waits the preview delay and then calls
    /// [`Self::gallery_hover_due`] with the returned serial. An unknown name (an error card)
    /// is never previewed.
    pub fn gallery_hover(&mut self, name: &str) -> u64 {
        self.hover_serial += 1;
        self.hovered = self.catalog.find(name).map(|theme| theme.name.clone());
        self.hover_serial
    }

    /// The delay of hover `serial` is over: it previews when it is still the latest hover and
    /// the gallery is still drawn.
    pub fn gallery_hover_due(&mut self, serial: u64) {
        if serial == self.hover_serial && self.hovered.is_some() && self.gallery_shown() {
            self.previewing.clone_from(&self.hovered);
        }
    }

    /// The pointer left the gallery: the kept theme comes back.
    pub fn gallery_leave(&mut self) {
        self.end_preview();
    }

    /// No hover, no preview (the pointer left, Esc, a page change, Settings closing).
    pub fn end_preview(&mut self) {
        self.hover_serial += 1;
        self.hovered = None;
        self.previewing = None;
    }

    /// A click on card `name`: the keyboard moves to it and the theme is kept for its slot.
    /// An unknown name (an error card, a card that just went) does nothing.
    pub fn gallery_click(&mut self, name: &str, keymap: &Keymap) -> Effect {
        let Some(at) = (self.gallery_cards().iter()).position(|card| &*card.name == name) else {
            return Effect::None;
        };
        let left = self.move_focus(Focus::Gallery(at), keymap);
        if left != Effect::None {
            return left;
        }
        self.keep_card(at)
    }

    /// Enter, Space or a click on card `at`.
    fn keep_card(&mut self, at: usize) -> Effect {
        let Some((name, dark)) = (self.gallery_cards().get(at)).map(|c| (c.name.clone(), c.dark))
        else {
            return Effect::None;
        };
        self.end_preview();
        if self.read_only() {
            return Effect::None;
        }
        Effect::KeepTheme { name, dark }
    }

    /// What the keyboard previews: the card it is on.
    fn focus_preview(&self) -> Option<SharedString> {
        self.focused_card().map(|card| card.name.clone())
    }

    /// Where an arrow key takes the keyboard from card `at`: Left / Up and Right / Down step
    /// through the cards in reading order, across the two groups; Up from the first card goes
    /// to the search box and Down from the last one to the first row.
    fn gallery_move(&self, at: usize, motion: Motion, keymap: &Keymap) -> Option<Focus> {
        let last = self.gallery_cards().len() - 1;
        match motion {
            Motion::Left => Some(Focus::Gallery(at.saturating_sub(1))),
            Motion::Right => Some(Focus::Gallery((at + 1).min(last))),
            Motion::Up if at == 0 => Some(Focus::Find),
            Motion::Up => Some(Focus::Gallery(at - 1)),
            Motion::Down if at >= last => (!self.rows(keymap).is_empty())
                .then_some(Focus::Row(0))
                .or(Some(Focus::Gallery(last))),
            Motion::Down => Some(Focus::Gallery(at + 1)),
            _ => None,
        }
    }

    /// Where Down from the search box goes: the gallery when it is drawn, else the first row.
    fn after_find(&self, keymap: &Keymap) -> Option<Focus> {
        if self.gallery_shown() {
            return Some(Focus::Gallery(self.gallery_at));
        }
        (!self.rows(keymap).is_empty()).then_some(Focus::Row(0))
    }

    pub fn rows(&self, keymap: &Keymap) -> Vec<Row> {
        if self.searching() {
            return self
                .hits()
                .iter()
                .map(|hit| Row::Setting(hit.setting))
                .collect();
        }
        match self.tab {
            Tab::Settings(page) => SETTINGS
                .iter()
                .filter(|s| s.page == page && !s.hidden)
                .map(Row::Setting)
                .collect(),
            Tab::Machines | Tab::PullRequests | Tab::Prompts => Vec::new(),
            Tab::Keyboard => {
                let query = self.search.trim().to_lowercase();
                Command::all()
                    .into_iter()
                    .filter(|&command| {
                        query.is_empty()
                            || palette::title(command).to_lowercase().contains(&query)
                            || keymap.label(command).to_lowercase().contains(&query)
                    })
                    .map(Row::Binding)
                    .collect()
            }
        }
    }

    /// A non-blank query is typed in the search box: the right side lists matches of every page.
    pub fn searching(&self) -> bool {
        !self.find.trim().is_empty()
    }

    /// The matches of the query, in the order of [`Self::rows`] (empty without a query). The
    /// result is cached under the query text it was computed for, so a render or key press
    /// computes the search once, and an edit of `find` by any path just misses the cache.
    pub fn hits(&self) -> Rc<Vec<Hit>> {
        let query = self.find.trim();
        if query.is_empty() {
            return Rc::default();
        }
        let mut cache = self.hit_cache.borrow_mut();
        match cache.as_ref() {
            Some((cached, hits)) if cached == query => hits.clone(),
            _ => {
                let hits = Rc::new(search(query));
                *cache = Some((query.to_owned(), hits.clone()));
                hits
            }
        }
    }

    /// The title of the right side: "Search results", else the page.
    pub fn heading(&self) -> &'static str {
        if self.searching() {
            "Search results"
        } else {
            self.tab.title()
        }
    }

    /// The sentence under the right side's title.
    pub fn lead(&self) -> &'static str {
        if self.searching() {
            "Matches from every page; select one to change it."
        } else {
            self.tab.lead()
        }
    }

    /// The pages to dim in the navigation: while a query is typed, those without a match (the
    /// shortcut, machine and prompt pages are never searched).
    pub fn dimmed_tabs(&self) -> Vec<Tab> {
        if !self.searching() {
            return Vec::new();
        }
        let pages: HashSet<Page> = self.hits().iter().map(|hit| hit.setting.page).collect();
        Tab::all()
            .into_iter()
            .filter(|tab| match tab {
                Tab::Settings(page) => !pages.contains(page),
                _ => true,
            })
            .collect()
    }

    /// Esc, or the empty state's "Clear search": the query goes, the keyboard stays in the box.
    pub fn clear_find(&mut self) -> Effect {
        let effect = self.commit_draft();
        self.find = Input::default();
        self.focus = Focus::Find;
        effect
    }

    /// The index of the card (see [`grouped`]) that holds row `index`: the scroll position.
    pub fn group_of(&self, index: usize, keymap: &Keymap) -> usize {
        let rows = self.rows(keymap);
        grouped(&rows, self.searching())
            .iter()
            .position(|group| group.rows.iter().any(|(i, _)| *i == index))
            .unwrap_or(0)
    }

    /// The value the file holds (the defaults when the file is broken).
    fn current(&self, setting: &Setting) -> String {
        match &self.settings {
            Ok(settings) => setting.current(settings),
            Err(_) => setting.current(&Settings::default()),
        }
    }

    /// What the row shows: the draft while it is edited, else the file's value.
    pub fn shown(&self, setting: &Setting) -> String {
        match &self.draft {
            Some((edited, input)) if edited.id() == setting.id() => input.to_string(),
            _ => self.current(setting),
        }
    }

    fn write(&self, setting: &'static Setting, text: String) -> Effect {
        if self.read_only() {
            return Effect::None;
        }
        Effect::Write { setting, text }
    }

    /// Ends the draft; a changed one is written.
    fn commit_draft(&mut self) -> Effect {
        match self.draft.take() {
            Some((setting, input)) if *input != *self.current(setting) => {
                self.write(setting, input.to_string())
            }
            _ => Effect::None,
        }
    }

    /// Moves the keyboard to `focus`, writing a draft it leaves; a text row starts a draft.
    fn move_focus(&mut self, focus: Focus, keymap: &Keymap) -> Effect {
        let effect = self.commit_draft();
        self.capture = None;
        self.list_pick = None;
        self.focus = focus;
        if let Focus::Row(i) = focus
            && let Some(Row::Setting(setting)) = self.rows(keymap).get(i).copied()
            && matches!(setting.kind, Kind::Text | Kind::Number)
        {
            self.draft = Some((setting, Input::from(self.current(setting))));
        }
        if let Focus::Gallery(at) = focus {
            self.gallery_at = at;
        }
        // The keyboard on a card previews it (no delay); anywhere else ends that preview.
        self.previewing = self.focus_preview();
        effect
    }

    pub fn set_tab(&mut self, tab: Tab) -> Effect {
        let effect = self.commit_draft();
        self.tab = tab;
        self.find = Input::default();
        if tab == Tab::Prompts {
            // The folder is read when the page opens (spec 2026-11-04 section 7.2).
            self.prompts.stale = true;
        }
        self.focus = Focus::Tabs;
        self.capture = None;
        self.add = None;
        self.list_pick = None;
        self.end_preview();
        effect
    }

    /// Enter / Space / a click on the focused row.
    fn activate(&mut self, keymap: &Keymap) -> Effect {
        if let Focus::Gallery(at) = self.focus {
            return self.keep_card(at);
        }
        if let Focus::Add(_) = self.focus {
            return self.submit_add();
        }
        let Focus::Row(i) = self.focus else {
            return Effect::None;
        };
        match self.rows(keymap).get(i).copied() {
            Some(Row::Binding(command)) => {
                self.capture = Some(command);
                Effect::None
            }
            Some(Row::Setting(setting)) => match setting.kind {
                Kind::Bool => {
                    let on = self.current(setting) == "true";
                    self.write(setting, (!on).to_string())
                }
                Kind::Choice(choices) => {
                    let now = self.current(setting);
                    let at = choices.iter().position(|c| *c == now).unwrap_or(0);
                    self.write(setting, choices[(at + 1) % choices.len()].to_owned())
                }
                Kind::Font | Kind::List(_) if !self.read_only() => {
                    self.list_pick = Some(ListPick {
                        setting,
                        query: Input::default(),
                        selected: 0,
                    });
                    Effect::None
                }
                Kind::Font | Kind::List(_) => Effect::None,
                // Enter in a text row: write it and keep editing.
                Kind::Text | Kind::Number => {
                    let effect = self.commit_draft();
                    let text = match &effect {
                        Effect::Write { text, .. } => text.clone(),
                        _ => self.current(setting),
                    };
                    self.draft = Some((setting, Input::from(text)));
                    effect
                }
            },
            None => Effect::None,
        }
    }

    /// A click: focus, then act like Enter (a text or choice row only takes the keyboard). A
    /// click that leaves a changed draft writes that draft first; the next click acts.
    pub fn click(&mut self, focus: Focus, keymap: &Keymap) -> Effect {
        let left = self.move_focus(focus, keymap);
        if left != Effect::None {
            return left;
        }
        match focus {
            Focus::Row(i)
                if !self
                    .rows(keymap)
                    .get(i)
                    .is_some_and(Row::click_focuses_only) =>
            {
                self.activate(keymap)
            }
            _ => Effect::None,
        }
    }

    pub fn choose(&mut self, setting: &'static Setting, text: &str) -> Effect {
        self.list_pick = None;
        self.write(setting, text.to_owned())
    }

    pub fn reset(&mut self, command: Command) -> Effect {
        self.capture = None;
        Effect::Bind {
            command,
            keys: None,
        }
    }

    /// The pick's choices matching its query: for a font `""` (Default) first, then the
    /// installed fonts; for a list its names.
    pub fn list_choices(&self) -> Vec<String> {
        let Some(pick) = self.list_pick.as_ref() else {
            return Vec::new();
        };
        let query = pick.query.trim().to_lowercase();
        let matches = |name: &str| name.to_lowercase().contains(&query);
        if let Kind::List(names) = pick.setting.kind {
            // The theme slots offer the catalog (every built-in and the files of their own
            // appearance); any other list is its fixed table.
            let all: Vec<String> = match pick.setting.id().as_str() {
                "ui.dark_theme" => self.catalog.slot_names(true),
                "ui.light_theme" => self.catalog.slot_names(false),
                _ => names.iter().map(|name| (*name).to_owned()).collect(),
            };
            return all.into_iter().filter(|name| matches(name)).collect();
        }
        let mut choices = Vec::new();
        if query.is_empty() {
            choices.push(String::new());
        }
        choices.extend(self.fonts.iter().filter(|font| matches(font)).cloned());
        choices
    }

    fn step_focus(&mut self, back: bool, keymap: &Keymap) -> Effect {
        let mut order = vec![Focus::Tabs, Focus::Find];
        if self.gallery_shown() {
            order.push(Focus::Gallery(self.gallery_at));
        }
        if !self.searching() {
            if self.tab == Tab::Keyboard {
                order.push(Focus::Search);
            }
            if self.tab == Tab::Prompts {
                order.push(Focus::Prompts(Spot::List));
                if self.prompts.draft.is_some() {
                    order.extend([Spot::Name, Spot::Body].map(Focus::Prompts));
                }
            }
            if self.add.is_some() {
                order.extend([Field::Name, Field::Host, Field::Mk].map(Focus::Add));
            }
        }
        order.extend((0..self.rows(keymap).len()).map(Focus::Row));
        let at = order.iter().position(|f| *f == self.focus).unwrap_or(0);
        let next = if back {
            at.checked_sub(1).unwrap_or(order.len() - 1)
        } else {
            (at + 1) % order.len()
        };
        self.move_focus(order[next], keymap)
    }

    /// Tab (`!back`) / Shift+Tab has no stop left in the page list, search box and rows: the
    /// keyboard leaves them for the dialog's buttons ([`crate::dialog_focus::nav`]). Never while
    /// a shortcut is being captured or a list pick is open: those keep Tab.
    pub fn chain_edge(&self, back: bool, keymap: &Keymap) -> bool {
        if self.capture.is_some() || self.list_pick.is_some() {
            return false;
        }
        if back {
            return self.focus == Focus::Tabs;
        }
        let rows = self.rows(keymap).len();
        let plain_page = !self.searching()
            && self.tab != Tab::Keyboard
            && self.tab != Tab::Prompts
            && self.add.is_none();
        match self.focus {
            Focus::Row(i) => i + 1 >= rows,
            Focus::Find => rows == 0 && (self.searching() || plain_page),
            Focus::Search => rows == 0,
            Focus::Add(field) => field == Field::Mk,
            Focus::Prompts(spot) => spot == self.prompts_last_spot(),
            // The search box always follows the page list.
            Focus::Tabs | Focus::Gallery(_) => false,
        }
    }

    /// Writes a draft before the keyboard leaves for the buttons.
    pub fn leave(&mut self) -> Effect {
        self.commit_draft()
    }

    /// The keyboard came back from the buttons: Tab lands on the page list, Shift+Tab on the
    /// last row.
    pub fn enter(&mut self, forward: bool, keymap: &Keymap) {
        let last = match self.rows(keymap).len() {
            0 if self.searching() => Focus::Find,
            0 if self.tab == Tab::Keyboard => Focus::Search,
            0 if self.add.is_some() => Focus::Add(Field::Mk),
            0 if self.tab == Tab::Prompts => Focus::Prompts(self.prompts_last_spot()),
            0 => Focus::Find,
            count => Focus::Row(count - 1),
        };
        // `leave` already wrote any draft, so there is no effect to apply.
        let _ = self.move_focus(if forward { Focus::Tabs } else { last }, keymap);
    }

    fn list_key(&mut self, key: DialogKey) -> Effect {
        let choices = self.list_choices();
        let last = choices.len().saturating_sub(1);
        let Some(pick) = self.list_pick.as_mut() else {
            return Effect::None;
        };
        match key {
            DialogKey::Cancel => self.list_pick = None,
            DialogKey::Move {
                motion: Motion::Up, ..
            } => pick.selected = pick.selected.saturating_sub(1),
            DialogKey::Move {
                motion: Motion::Down,
                ..
            } => pick.selected = (pick.selected + 1).min(last),
            DialogKey::Enter | DialogKey::Save => {
                let setting = pick.setting;
                let choice = choices.get(pick.selected).cloned();
                self.list_pick = None;
                return choice.map_or(Effect::None, |font| self.write(setting, font));
            }
            DialogKey::Insert(text) => {
                pick.query.insert(&text);
                pick.selected = 0;
            }
            other => {
                if pick.query.edit(&other) {
                    pick.selected = 0;
                }
            }
        }
        Effect::None
    }

    /// A key; when it hides the gallery (a query), the preview ends, so clearing the query
    /// does not bring a stale one back.
    pub fn key(&mut self, keystroke: &Keystroke, paste: Option<&str>, keymap: &Keymap) -> Effect {
        let effect = self.key_inner(keystroke, paste, keymap);
        if self.previewing.is_some() && !self.gallery_shown() {
            self.end_preview();
        }
        effect
    }

    fn key_inner(&mut self, keystroke: &Keystroke, paste: Option<&str>, keymap: &Keymap) -> Effect {
        if let Some(command) = self.capture.take() {
            if keystroke.key == "escape" && keystroke.modifiers == Default::default() {
                return Effect::None;
            }
            if !bindable(command, keystroke) {
                self.errors.insert(
                    command.name(),
                    crate::os_text!(
                        "Use Ctrl, Alt or Win with the key (or a function key)",
                        "Use ⌃, ⌥ or ⌘ with the key (or a function key)",
                    )
                    .to_owned(),
                );
                return Effect::None;
            }
            return Effect::Bind {
                command,
                keys: Some(keystroke.unparse()),
            };
        }
        // The page is hidden while a query shows results, so they do nothing then.
        if self.tab == Tab::Prompts
            && !self.searching()
            && let Some(action) = prompts_shortcut(keystroke)
        {
            return Effect::Prompts(action);
        }
        if find_shortcut(keystroke) {
            return self.move_focus(Focus::Find, keymap);
        }
        let Some(key) = dialog_key(keystroke) else {
            return Effect::None;
        };
        if self.list_pick.is_some() {
            return self.list_key(key);
        }
        if self.tab == Tab::Prompts
            && let Focus::Prompts(spot) = self.focus
            && let Some(effect) = self.prompts_key(spot, &key, paste)
        {
            return effect;
        }
        if let Focus::Gallery(at) = self.focus
            && let DialogKey::Move {
                motion,
                extend: false,
            } = &key
            && let Some(next) = self.gallery_move(at, *motion, keymap)
        {
            return self.move_focus(next, keymap);
        }
        match key {
            DialogKey::Cancel => {
                self.end_preview();
                if let Some((setting, input)) = &self.draft
                    && **input != *self.current(setting)
                {
                    let setting = *setting;
                    self.draft = Some((setting, Input::from(self.current(setting))));
                    return Effect::None;
                }
                if !self.find.is_empty() {
                    return self.clear_find();
                }
                if self.add.is_some() {
                    self.close_add();
                    return Effect::None;
                }
                if self.focus == Focus::Search && !self.search.is_empty() {
                    self.search = Input::default();
                    return Effect::None;
                }
                Effect::Close
            }
            DialogKey::SwitchField => self.step_focus(keystroke.modifiers.shift, keymap),
            DialogKey::Move {
                motion: motion @ (Motion::Up | Motion::Down),
                extend: false,
            } => {
                let up = motion == Motion::Up;
                match self.focus {
                    Focus::Tabs => {
                        let tabs = Tab::all();
                        let at = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
                        let next = if up {
                            at.saturating_sub(1)
                        } else {
                            (at + 1).min(tabs.len() - 1)
                        };
                        self.set_tab(tabs[next])
                    }
                    Focus::Row(i) => {
                        let last = self.rows(keymap).len().saturating_sub(1);
                        // Up from the first row goes back to the last gallery card.
                        if up && i == 0 && self.gallery_shown() {
                            let cards = self.gallery_cards().len();
                            return self.move_focus(Focus::Gallery(cards - 1), keymap);
                        }
                        let next = if up {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(last)
                        };
                        self.move_focus(Focus::Row(next), keymap)
                    }
                    Focus::Find if !up => match self.after_find(keymap) {
                        Some(focus) => self.move_focus(focus, keymap),
                        None => Effect::None,
                    },
                    Focus::Find
                    | Focus::Search
                    | Focus::Gallery(_)
                    | Focus::Add(_)
                    | Focus::Prompts(_) => Effect::None,
                }
            }
            DialogKey::Enter | DialogKey::Save => self.activate(keymap),
            DialogKey::Insert(text)
                if text == " "
                    && self.draft.is_none()
                    && !matches!(self.focus, Focus::Search | Focus::Find | Focus::Add(_)) =>
            {
                self.activate(keymap)
            }
            DialogKey::Paste => {
                if let Some(text) = paste {
                    self.edit_text(|input| {
                        input.insert(text);
                    });
                }
                Effect::None
            }
            DialogKey::Insert(text) => {
                self.edit_text(|input| {
                    input.insert(&text);
                });
                Effect::None
            }
            other => {
                self.edit_text(|input| {
                    input.edit(&other);
                });
                Effect::None
            }
        }
    }

    /// Applies `edit` to the text that has the keyboard: the search box or the draft.
    fn edit_text(&mut self, edit: impl FnOnce(&mut Input)) {
        if self.focus == Focus::Find {
            edit(&mut self.find);
        } else if self.focus == Focus::Search {
            edit(&mut self.search);
        } else if let Focus::Add(field) = self.focus
            && let Some(form) = &mut self.add
        {
            // What was refused is being fixed.
            form.invalid = None;
            edit(form.input_mut(field));
        } else if let Some((_, input)) = &mut self.draft {
            edit(input);
        }
    }

    /// The text a typed key edits: the font search, the search box or the draft (`None` while
    /// a shortcut is being recorded). The shell copies its selection on Ctrl+C / Ctrl+X.
    pub fn typing(&self) -> Option<&Input> {
        if self.capture.is_some() {
            None
        } else if let Some(pick) = &self.list_pick {
            Some(&pick.query)
        } else if self.focus == Focus::Find {
            Some(&self.find)
        } else if self.focus == Focus::Search {
            Some(&self.search)
        } else if let Focus::Add(field) = self.focus {
            self.add.as_ref().map(|form| form.input(field))
        } else if let Focus::Prompts(spot) = self.focus {
            let draft = self.prompts.draft.as_ref();
            match spot {
                Spot::Name => draft.map(|draft| &draft.name),
                Spot::Body => draft.map(|draft| draft.body.input()),
                Spot::List => None,
            }
        } else {
            self.draft.as_ref().map(|(_, input)| input)
        }
    }

    /// "Add machine…": the empty form on the Machines page, the keyboard on its first field.
    pub fn open_add(&mut self) {
        self.tab = Tab::Machines;
        self.capture = None;
        self.list_pick = None;
        self.add = Some(AddForm::default());
        self.focus = Focus::Add(Field::Name);
    }

    /// `Machines::add` refused the machine: its message shows under the field, which takes the
    /// keyboard.
    pub fn add_refused(&mut self, invalid: Invalid) {
        self.focus = Focus::Add(invalid.field);
        if let Some(form) = &mut self.add {
            form.invalid = Some(invalid);
        }
    }

    /// Save in the form (its button, or Enter in a field).
    pub fn submit_add(&self) -> Effect {
        (self.add.as_ref()).map_or(Effect::None, |form| Effect::AddMachine(form.machine()))
    }

    /// The machine was saved, or Cancel: the form closes.
    pub fn close_add(&mut self) {
        self.add = None;
        self.focus = Focus::Tabs;
    }

    /// "New prompt": an empty draft with the keyboard on its Name.
    pub fn prompts_new(&mut self) {
        self.prompts.start_new();
        self.focus = Focus::Prompts(Spot::Name);
    }

    /// The file of `name` was read: it is the draft now (the keyboard stays where it is).
    pub fn prompts_open(&mut self, name: &str, text: &str) {
        self.prompts.open(name, text);
    }

    /// The folder was read.
    pub fn prompts_loaded(&mut self, library: PromptLibrary) {
        self.prompts.reload(library);
        self.settle_prompts_focus();
    }

    /// The open prompt was deleted.
    pub fn prompts_deleted(&mut self) {
        self.prompts.draft = None;
        self.settle_prompts_focus();
    }

    /// A write ran; `true` when the file holds the draft now. A refused name takes the keyboard.
    pub fn prompts_written(&mut self, written: Written) -> bool {
        let saved = self.prompts.written(written);
        if (self.prompts.draft.as_ref()).is_some_and(|draft| draft.name_error.is_some()) {
            self.focus = Focus::Prompts(Spot::Name);
        }
        saved
    }

    /// The editor spots need a draft: without one the keyboard goes back to the list.
    fn settle_prompts_focus(&mut self) {
        if matches!(self.focus, Focus::Prompts(Spot::Name | Spot::Body))
            && self.prompts.draft.is_none()
        {
            self.focus = Focus::Prompts(Spot::List);
        }
    }

    /// The last keyboard stop of the Prompts page before its buttons.
    fn prompts_last_spot(&self) -> Spot {
        if self.prompts.draft.is_some() {
            Spot::Body
        } else {
            Spot::List
        }
    }

    fn prompts_step(&self, by: i32) -> Effect {
        match self.prompts.neighbour(by) {
            Some(name) => Effect::Prompts(PromptAction::Open(name)),
            None => Effect::None,
        }
    }

    /// A key on the Prompts page's list, Name field or text. `None` = the generic handling
    /// applies (Esc closes, Tab moves).
    fn prompts_key(&mut self, spot: Spot, key: &DialogKey, paste: Option<&str>) -> Option<Effect> {
        match (spot, key) {
            (_, DialogKey::Cancel | DialogKey::SwitchField) => None,
            (_, DialogKey::Save) => Some(Effect::Prompts(PromptAction::Save)),
            (
                Spot::List,
                DialogKey::Move {
                    motion: Motion::Up,
                    extend: false,
                },
            ) => Some(self.prompts_step(-1)),
            (
                Spot::List,
                DialogKey::Move {
                    motion: Motion::Down,
                    extend: false,
                },
            ) => Some(self.prompts_step(1)),
            (Spot::List, DialogKey::Enter) => {
                if self.prompts.draft.is_some() {
                    self.focus = Focus::Prompts(Spot::Name);
                }
                Some(Effect::None)
            }
            (Spot::List, _) => Some(Effect::None),
            (Spot::Name, DialogKey::Enter) => {
                self.focus = Focus::Prompts(Spot::Body);
                Some(Effect::None)
            }
            (
                Spot::Name,
                DialogKey::Move {
                    motion: Motion::Up | Motion::Down,
                    ..
                },
            ) => Some(Effect::None),
            (Spot::Name, key) => {
                if let Some(draft) = self.prompts.draft.as_mut() {
                    // What was refused is being fixed.
                    draft.name_error = None;
                    match key {
                        // A name is one line.
                        DialogKey::Paste => {
                            let line = paste.and_then(|text| text.lines().next());
                            draft.name.insert(line.unwrap_or_default());
                        }
                        DialogKey::Insert(text) => {
                            draft.name.insert(text);
                        }
                        other => {
                            draft.name.edit(other);
                        }
                    }
                }
                Some(Effect::None)
            }
            (Spot::Body, key) => {
                if let Some(draft) = self.prompts.draft.as_mut() {
                    match key {
                        DialogKey::Paste => draft.body.insert(paste.unwrap_or_default()),
                        other => {
                            draft.body.key(other.clone());
                        }
                    }
                }
                Some(Effect::None)
            }
        }
    }

    /// The file changed (a write, a hand edit): new values; the open draft stays.
    pub fn reload(&mut self, settings: Result<Settings, String>) {
        self.settings = settings;
    }

    pub fn written(&mut self, setting: &Setting, result: Result<(), String>) {
        match result {
            Ok(()) => self.errors.remove(&setting.id()),
            Err(error) => self.errors.insert(setting.id(), error),
        };
    }

    pub fn bound(&mut self, command: Command, result: Result<(), String>) {
        match result {
            Ok(()) => self.errors.remove(&command.name()),
            Err(error) => self.errors.insert(command.name(), error),
        };
    }
}

/// A refused binding, for its row.
pub fn binding_error(error: &KeymapError) -> String {
    match error {
        KeymapError::Duplicate { keys, other, .. } => match Command::from_name(other) {
            Some(other) => format!(
                "{} is used by \"{}\"",
                keys_label(keys),
                palette::title(other)
            ),
            None => error.to_string(),
        },
        KeymapError::InvalidKeys { keys, .. } => format!("{keys} cannot be a shortcut"),
        other => other.to_string(),
    }
}

/// Ctrl+N (new prompt) and Ctrl+S (save) of the Prompts page; Cmd+N / Cmd+S on macOS, where
/// Ctrl+N stays the next-line key of a field. They are page keys
/// of the dialog, not commands of `keymap.toml`.
pub fn prompts_shortcut(keystroke: &Keystroke) -> Option<PromptAction> {
    prompts_shortcut_for(keystroke, Os::CURRENT)
}

/// [`prompts_shortcut`] for `os`. On macOS Ctrl+N is the Emacs next-line key of a field.
pub fn prompts_shortcut_for(keystroke: &Keystroke, os: Os) -> Option<PromptAction> {
    let m = keystroke.modifiers;
    let mod_ok = match os {
        Os::Mac => m.platform && !m.control,
        Os::Windows | Os::Linux => m.control && !m.platform,
    };
    if !mod_ok || m.alt || m.shift {
        return None;
    }
    match keystroke.key.as_str() {
        "n" => Some(PromptAction::New),
        "s" => Some(PromptAction::Save),
        _ => None,
    }
}

/// Ctrl+F (Cmd+F on macOS): the keyboard goes to the search box from anywhere in the dialog.
pub fn find_shortcut(keystroke: &Keystroke) -> bool {
    find_shortcut_for(keystroke, Os::CURRENT)
}

/// [`find_shortcut`] for `os`. On macOS Ctrl+F is the Emacs forward-char key of a field.
pub fn find_shortcut_for(keystroke: &Keystroke, os: Os) -> bool {
    let m = keystroke.modifiers;
    let mod_ok = match os {
        Os::Mac => m.platform && !m.control,
        Os::Windows | Os::Linux => m.control && !m.platform,
    };
    keystroke.key == "f" && mod_ok && !m.shift && !m.alt
}

#[cfg(test)]
mod find_shortcut_tests {
    use super::*;

    #[test]
    fn only_plain_ctrl_f_finds() {
        let key = |keys: &str| Keystroke::parse(keys).unwrap();
        assert!(find_shortcut_for(&key("ctrl-f"), Os::Windows));
        assert!(!find_shortcut_for(&key("ctrl-shift-f"), Os::Windows));
        assert!(!find_shortcut_for(&key("f"), Os::Windows));
    }

    #[test]
    fn cmd_f_finds_on_mac() {
        let key = |keys: &str| Keystroke::parse(keys).unwrap();
        assert!(find_shortcut_for(&key("cmd-f"), Os::Mac));
        assert!(!find_shortcut_for(&key("ctrl-f"), Os::Mac));
        assert!(!find_shortcut_for(&key("cmd-shift-f"), Os::Mac));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompts_page::Write;
    use crate::theme::{Palette, Theme};
    use crate::theme_catalog::ThemeCatalog;
    use mkrew_core::prompt::{NameError, Prompt, PromptError};
    use mkrew_core::settings::Settings;

    fn key(keys: &str) -> Keystroke {
        Keystroke::parse(keys).unwrap()
    }

    /// A key that types `text` (Space types " ").
    fn typed(text: &str) -> Keystroke {
        let mut keystroke = key(if text == " " { "space" } else { text });
        keystroke.key_char = Some(text.into());
        keystroke
    }

    fn dialog() -> SettingsDialog {
        SettingsDialog::new(
            Ok(Settings::default()),
            vec!["Inter".into(), "JetBrains Mono".into()],
        )
    }

    /// Every page opens with one plain sentence under its title, and has its own nav icon.
    #[test]
    fn every_page_has_a_one_sentence_lead_and_its_own_icon() {
        let mut seen: Vec<Icon> = Vec::new();
        for tab in Tab::all() {
            let lead = tab.lead();
            assert!(
                lead.ends_with('.') && lead.matches('.').count() == 1,
                "{tab:?}: one sentence with one full stop: {lead}"
            );
            assert!(
                lead.chars().next().is_some_and(char::is_uppercase),
                "{tab:?}: starts with a capital: {lead}"
            );
            assert!(lead.len() <= 90, "{tab:?}: a lead fits one line: {lead}");
            assert!(!lead.contains(['-', '–']), "{tab:?}: no dash: {lead}");
            assert!(!seen.contains(&tab.icon()), "{tab:?}: icon already used");
            seen.push(tab.icon());
        }
    }

    #[test]
    fn a_search_leads_with_its_own_sentence() {
        let mut d = dialog();
        let page = d.lead();
        d.find.insert("theme");
        assert_ne!(d.lead(), page);
        assert!(d.lead().ends_with('.'));
    }

    fn setting(id: &str) -> &'static Setting {
        SETTINGS.iter().find(|s| s.id() == id).unwrap()
    }

    /// Puts the keyboard on the row of `id` with Tab / arrows only (no click: a click on a
    /// switch would toggle it).
    fn focus_on(d: &mut SettingsDialog, id: &str, keymap: &Keymap) {
        d.set_tab(Tab::Settings(setting(id).page));
        let index = d
            .rows(keymap)
            .iter()
            .position(|row| matches!(row, Row::Setting(s) if s.id() == id))
            .unwrap();
        d.key(&key("tab"), None, keymap);
        d.key(&key("tab"), None, keymap);
        if matches!(d.focus, Focus::Gallery(_)) {
            d.key(&key("tab"), None, keymap);
        }
        for _ in 0..index {
            d.key(&key("down"), None, keymap);
        }
        assert_eq!(d.focus, Focus::Row(index));
    }

    /// A theme file for a copy of Mkrew Dark (`dark`) or Mkrew Light named `name`.
    fn file_theme(name: &str, dark: bool) -> (String, Result<String, String>) {
        let base = if dark { Theme::dark() } else { Theme::light() };
        (
            format!("{name}.toml"),
            Ok(crate::theme_file::render(name, &Palette::from_theme(&base))),
        )
    }

    /// Appearance with the built-ins, a dark file theme "Aurora", a light one "Dawn" and an
    /// error card.
    fn gallery_dialog() -> SettingsDialog {
        let mut d = dialog();
        d.set_catalog(ThemeCatalog::from_files(vec![
            file_theme("Aurora", true),
            file_theme("Dawn", false),
            ("bad.toml".to_owned(), Ok("oops".to_owned())),
        ]));
        d.set_tab(Tab::Settings(Page::Appearance));
        d
    }

    fn card_names(d: &SettingsDialog) -> Vec<String> {
        (d.gallery_cards().iter())
            .map(|card| card.name.to_string())
            .collect()
    }

    fn previewing(d: &SettingsDialog) -> Option<String> {
        d.previewing().map(ToString::to_string)
    }

    /// Tab, Tab: the page list, the search box, then the gallery.
    fn to_gallery(d: &mut SettingsDialog, keymap: &Keymap) {
        d.key(&key("tab"), None, keymap);
        d.key(&key("tab"), None, keymap);
        assert_eq!(d.focus, Focus::Gallery(0));
    }

    #[test]
    fn the_gallery_lists_dark_then_light_without_the_error_card() {
        let d = gallery_dialog();
        let names = card_names(&d);
        let dark = crate::theme::THEMES.iter().filter(|e| e.dark).count();
        assert_eq!(names[0], "Mkrew Dark");
        assert_eq!(
            names[dark - 1],
            "Everforest Dark",
            "built-in darks in table order"
        );
        assert_eq!(names[dark], "Aurora", "then the dark files");
        assert_eq!(names[dark + 1], "Mkrew Light", "then the light group");
        assert_eq!(names.last().map(String::as_str), Some("Dawn"));
        assert!(!names.iter().any(|name| name == "bad"));
        assert_eq!(names.len(), crate::theme::THEMES.len() + 2);
    }

    #[test]
    fn the_gallery_shows_on_appearance_with_no_query_only() {
        let mut d = gallery_dialog();
        assert!(d.gallery_shown());
        d.find = Input::from("theme");
        assert!(!d.gallery_shown());
        d.find = Input::default();
        d.set_tab(Tab::Settings(Page::General));
        assert!(!d.gallery_shown());
    }

    #[test]
    fn a_hover_previews_after_the_delay_and_a_newer_hover_wins() {
        let mut d = gallery_dialog();
        let first = d.gallery_hover("Dracula");
        assert_eq!(previewing(&d), None, "nothing before the delay");
        let second = d.gallery_hover("One Dark");
        d.gallery_hover_due(first);
        assert_eq!(previewing(&d), None, "the first timer is stale");
        d.gallery_hover_due(second);
        assert_eq!(previewing(&d).as_deref(), Some("One Dark"));
    }

    #[test]
    fn leaving_the_gallery_restores_and_a_late_timer_does_nothing() {
        let mut d = gallery_dialog();
        let serial = d.gallery_hover("Dracula");
        d.gallery_hover_due(serial);
        assert!(d.previewing().is_some());
        d.gallery_leave();
        assert_eq!(previewing(&d), None);
        d.gallery_hover_due(serial);
        assert_eq!(previewing(&d), None, "the pointer is gone");
        assert_eq!(d.gallery_hover("No such theme"), serial + 2);
        d.gallery_hover_due(serial + 2);
        assert_eq!(previewing(&d), None, "an unknown card never previews");
    }

    #[test]
    fn a_click_keeps_the_theme_in_its_own_slot_and_ends_the_preview() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        let serial = d.gallery_hover("Dawn");
        d.gallery_hover_due(serial);
        assert_eq!(
            d.gallery_click("Dawn", &keymap),
            Effect::KeepTheme {
                name: "Dawn".into(),
                dark: false
            }
        );
        assert_eq!(previewing(&d), None);
        let at = card_names(&d).iter().position(|n| n == "Aurora").unwrap();
        assert_eq!(
            d.gallery_click("Aurora", &keymap),
            Effect::KeepTheme {
                name: "Aurora".into(),
                dark: true
            }
        );
        assert_eq!(
            d.focus,
            Focus::Gallery(at),
            "the keyboard follows the click"
        );
    }

    #[test]
    fn an_error_card_or_an_unknown_name_is_not_clickable() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        let focus = d.focus;
        assert_eq!(d.gallery_click("bad", &keymap), Effect::None);
        assert_eq!(d.gallery_click("bad.toml", &keymap), Effect::None);
        assert_eq!(d.focus, focus);
    }

    #[test]
    fn the_keyboard_previews_a_card_and_enter_keeps_it() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        to_gallery(&mut d, &keymap);
        assert_eq!(previewing(&d).as_deref(), Some("Mkrew Dark"), "no delay");
        d.key(&key("right"), None, &keymap);
        assert_eq!(previewing(&d).as_deref(), Some("Tern Dark"));
        assert_eq!(
            d.key(&key("enter"), None, &keymap),
            Effect::KeepTheme {
                name: "Tern Dark".into(),
                dark: true
            }
        );
        assert_eq!(previewing(&d), None);
        d.key(&key("right"), None, &keymap);
        assert_eq!(
            d.key(&typed(" "), None, &keymap),
            Effect::KeepTheme {
                name: "One Dark".into(),
                dark: true
            },
            "Space acts like Enter"
        );
    }

    #[test]
    fn esc_restores_the_preview_and_then_closes_as_today() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        let serial = d.gallery_hover("Dracula");
        d.gallery_hover_due(serial);
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::Close);
        assert_eq!(previewing(&d), None);
    }

    #[test]
    fn arrows_walk_the_cards_in_reading_order_across_both_groups() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        let names = card_names(&d);
        to_gallery(&mut d, &keymap);
        let mut seen = vec![previewing(&d).unwrap()];
        for _ in 1..names.len() {
            d.key(&key("right"), None, &keymap);
            seen.push(previewing(&d).unwrap());
        }
        assert_eq!(
            seen, names,
            "dark cards, then light ones; the error card is skipped"
        );
        let last = names.len() - 1;
        d.key(&key("right"), None, &keymap);
        assert_eq!(d.focus, Focus::Gallery(last), "no wrap");
        d.key(&key("left"), None, &keymap);
        assert_eq!(d.focus, Focus::Gallery(last - 1));
        d.key(&key("down"), None, &keymap);
        d.key(&key("down"), None, &keymap);
        assert_eq!(
            d.focus,
            Focus::Row(0),
            "Down from the last card enters the rows"
        );
        assert_eq!(previewing(&d), None, "the preview ends with the focus");
        d.key(&key("tab"), None, &keymap);
        d.key(&key("tab"), None, &keymap);
        d.focus = Focus::Gallery(0);
        d.key(&key("up"), None, &keymap);
        assert_eq!(d.focus, Focus::Find, "Up from the first card goes back");
    }

    #[test]
    fn tab_reaches_the_gallery_once_and_returns_to_the_same_card() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        to_gallery(&mut d, &keymap);
        d.key(&key("right"), None, &keymap);
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Row(0), "one stop for the whole gallery");
        d.key(&key("shift-tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Gallery(1), "back on the card it left");
    }

    #[test]
    fn up_from_the_first_row_returns_to_the_last_card() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        to_gallery(&mut d, &keymap);
        let last = card_names(&d).len() - 1;
        d.focus = Focus::Gallery(last);
        d.key(&key("down"), None, &keymap);
        assert_eq!(d.focus, Focus::Row(0));
        d.key(&key("up"), None, &keymap);
        assert_eq!(d.focus, Focus::Gallery(last));
    }

    #[test]
    fn a_broken_settings_file_lets_cards_preview_but_never_writes() {
        let keymap = Keymap::defaults();
        let mut d = SettingsDialog::new(Err("settings.toml:2:1: oops".into()), Vec::new());
        d.set_tab(Tab::Settings(Page::Appearance));
        let serial = d.gallery_hover("Dracula");
        d.gallery_hover_due(serial);
        assert_eq!(previewing(&d).as_deref(), Some("Dracula"));
        assert_eq!(d.gallery_click("Dracula", &keymap), Effect::None);
        assert_eq!(previewing(&d), None);
    }

    #[test]
    fn a_new_catalog_ends_the_preview_of_a_card_that_is_gone() {
        let mut d = gallery_dialog();
        let serial = d.gallery_hover("Aurora");
        d.gallery_hover_due(serial);
        assert!(d.previewing().is_some());
        d.set_catalog(ThemeCatalog::builtin());
        assert_eq!(previewing(&d), None);
        let mut d = gallery_dialog();
        let serial = d.gallery_hover("Dracula");
        d.gallery_hover_due(serial);
        d.set_catalog(ThemeCatalog::builtin());
        assert_eq!(
            previewing(&d).as_deref(),
            Some("Dracula"),
            "a card that stays keeps its preview"
        );
    }

    #[test]
    fn the_keyboard_moves_to_a_card_that_exists_when_the_list_shrinks() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        to_gallery(&mut d, &keymap);
        for _ in 0..card_names(&d).len() {
            d.key(&key("right"), None, &keymap);
        }
        let built_in = crate::theme::THEMES.len();
        d.set_catalog(ThemeCatalog::builtin());
        assert_eq!(d.focus, Focus::Gallery(built_in - 1));
    }

    #[test]
    fn a_reload_keeps_the_last_card_by_name_while_focus_is_elsewhere() {
        let mut d = gallery_dialog();
        d.focus = Focus::Find;
        let last = card_names(&d).len() - 1;
        d.gallery_at = last;
        let name = card_names(&d)[last].clone();
        d.set_catalog(ThemeCatalog::from_files(vec![
            file_theme("Aurora", true),
            file_theme("Dawn", false),
            file_theme("Zenith", true),
        ]));
        assert_eq!(d.focus, Focus::Find, "focus is not moved to the gallery");
        assert_eq!(card_names(&d)[d.gallery_at], name);
        assert_eq!(d.gallery_at, last + 1, "a card was added before it");
    }

    #[test]
    fn a_reload_keeps_the_keyboard_and_its_preview_on_the_same_card() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        to_gallery(&mut d, &keymap);
        let light = card_names(&d)
            .iter()
            .position(|n| n == "Mkrew Light")
            .unwrap();
        d.move_focus(Focus::Gallery(light), &keymap);
        assert_eq!(previewing(&d).as_deref(), Some("Mkrew Light"));
        d.set_catalog(ThemeCatalog::from_files(vec![file_theme("Dawn", false)]));
        assert_eq!(
            d.focus,
            Focus::Gallery(light - 1),
            "a dark file went: the card moved up by one"
        );
        assert_eq!(d.focused_card().map(|c| &*c.name), Some("Mkrew Light"));
        assert_eq!(previewing(&d).as_deref(), Some("Mkrew Light"));
        // The focused card itself goes: the keyboard lands on a card and previews it.
        let dawn = card_names(&d).iter().position(|n| n == "Dawn").unwrap();
        d.move_focus(Focus::Gallery(dawn), &keymap);
        d.set_catalog(ThemeCatalog::builtin());
        let name = d.focused_card().map(|c| c.name.to_string());
        assert!(name.is_some());
        assert_eq!(previewing(&d), name);
    }

    #[test]
    fn a_preview_does_not_outlive_the_gallery() {
        let mut d = gallery_dialog();
        let serial = d.gallery_hover("Dracula");
        d.gallery_hover_due(serial);
        d.find = Input::from("font");
        assert_eq!(previewing(&d), None, "a query hides the gallery");
        let mut d = gallery_dialog();
        d.find = Input::from("font");
        let serial = d.gallery_hover("Dracula");
        d.gallery_hover_due(serial);
        d.find = Input::default();
        assert_eq!(
            previewing(&d),
            None,
            "a timer that fired while hidden did nothing"
        );
    }

    #[test]
    fn typing_a_query_ends_the_preview_for_good() {
        let keymap = Keymap::defaults();
        let mut d = gallery_dialog();
        let serial = d.gallery_hover("Dracula");
        d.gallery_hover_due(serial);
        assert!(previewing(&d).is_some());
        d.key(&key("ctrl-f"), None, &keymap);
        type_text(&mut d, "f", &keymap);
        assert!(!d.gallery_shown());
        d.find = Input::default();
        assert_eq!(
            previewing(&d),
            None,
            "clearing the query shows no stale preview"
        );
    }

    #[test]
    fn badges_name_the_slots_the_origin_and_low_contrast() {
        let mut d = dialog();
        let mut dim = Palette::from_theme(&Theme::dark());
        dim.fg = dim.bg;
        d.set_catalog(ThemeCatalog::from_files(vec![(
            "dim.toml".into(),
            Ok(crate::theme_file::render("Dim", &dim)),
        )]));
        // The names on screen: the kept theme of each slot.
        let (dark, light) = ("Mkrew Dark", "Mkrew Light");
        let badges = |d: &SettingsDialog, name: &str, shown: (&str, &str)| {
            SettingsDialog::card_badges(d.catalog.find(name).unwrap(), shown).collect::<Vec<_>>()
        };
        let shown = (dark, light);
        assert_eq!(badges(&d, "Mkrew Dark", shown), [Badge::DarkMode]);
        assert_eq!(badges(&d, "Mkrew Light", shown), [Badge::LightMode]);
        assert_eq!(badges(&d, "Dracula", shown), []);
        assert_eq!(badges(&d, "Dim", shown), [Badge::File, Badge::LowContrast]);
        let shown = ("Dim", light);
        assert_eq!(
            badges(&d, "Dim", shown),
            [Badge::DarkMode, Badge::File, Badge::LowContrast]
        );
        assert_eq!(badges(&d, "Mkrew Dark", shown), []);
        assert_eq!(Badge::LowContrast.label(), "Low contrast");
    }

    #[test]
    fn the_theme_slot_lists_add_the_files_of_their_appearance() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_catalog(ThemeCatalog::from_files(vec![
            file_theme("Aurora", true),
            file_theme("Dawn", false),
        ]));
        focus_on(&mut d, "ui.dark_theme", &keymap);
        d.key(&key("enter"), None, &keymap);
        let dark = d.list_choices();
        assert!(dark.contains(&"Aurora".to_owned()) && !dark.contains(&"Dawn".to_owned()));
        assert!(dark.contains(&"Dracula".to_owned()), "every built-in stays");
        d.key(&key("escape"), None, &keymap);
        focus_on(&mut d, "ui.light_theme", &keymap);
        d.key(&key("enter"), None, &keymap);
        let light = d.list_choices();
        assert!(light.contains(&"Dawn".to_owned()) && !light.contains(&"Aurora".to_owned()));
        assert!(light.contains(&"Dracula".to_owned()));
    }

    #[test]
    fn esc_cancels_capture_then_draft_then_closes() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Keyboard);
        assert_eq!(d.click(Focus::Row(0), &keymap), Effect::None);
        assert_eq!(d.capture, Some(Command::AddWorkspace));
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::None);
        assert_eq!(d.capture, None);
        focus_on(&mut d, "composer.file_ref", &keymap);
        d.key(&typed("x"), None, &keymap);
        assert_eq!(d.shown(setting("composer.file_ref")), "@{path}x");
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::None);
        assert_eq!(d.shown(setting("composer.file_ref")), "@{path}");
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::Close);
    }

    #[test]
    fn a_captured_keystroke_becomes_a_binding() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Keyboard);
        d.click(Focus::Row(0), &keymap);
        assert_eq!(
            d.key(&key("ctrl-shift-y"), None, &keymap),
            Effect::Bind {
                command: Command::AddWorkspace,
                keys: Some("ctrl-shift-y".into())
            }
        );
        assert_eq!(d.capture, None);
    }

    #[test]
    fn enter_writes_a_changed_draft_and_leaving_the_row_does_too() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        focus_on(&mut d, "ui.font_size", &keymap);
        d.key(&key("backspace"), None, &keymap);
        d.key(&typed("4"), None, &keymap);
        assert_eq!(
            d.key(&key("enter"), None, &keymap),
            Effect::Write {
                setting: setting("ui.font_size"),
                text: "14".into()
            }
        );
        d.key(&key("backspace"), None, &keymap);
        d.key(&typed("5"), None, &keymap);
        assert_eq!(
            d.key(&key("tab"), None, &keymap),
            Effect::Write {
                setting: setting("ui.font_size"),
                text: "15".into()
            }
        );
        // An unchanged draft writes nothing.
        focus_on(&mut d, "ui.font_size", &keymap);
        assert_eq!(d.key(&key("enter"), None, &keymap), Effect::None);
    }

    #[test]
    fn space_toggles_a_bool_and_enter_cycles_a_choice() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        focus_on(&mut d, "ui.diff_wrap", &keymap);
        assert_eq!(
            d.key(&typed(" "), None, &keymap),
            Effect::Write {
                setting: setting("ui.diff_wrap"),
                text: "false".into()
            }
        );
        focus_on(&mut d, "ui.theme", &keymap);
        assert_eq!(
            d.key(&key("enter"), None, &keymap),
            Effect::Write {
                setting: setting("ui.theme"),
                text: "light".into()
            }
        );
    }

    #[test]
    fn option_as_meta_is_a_switch() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        focus_on(&mut d, "terminal.option_as_meta", &keymap);
        assert_eq!(
            d.key(&typed(" "), None, &keymap),
            Effect::Write {
                setting: setting("terminal.option_as_meta"),
                text: "true".into()
            }
        );
    }

    #[test]
    fn a_broken_file_makes_settings_read_only_but_not_keys() {
        let keymap = Keymap::defaults();
        let mut d = SettingsDialog::new(Err("settings.toml:2:1: oops".into()), Vec::new());
        assert!(d.read_only());
        focus_on(&mut d, "ui.diff_wrap", &keymap);
        assert_eq!(d.key(&typed(" "), None, &keymap), Effect::None);
        assert_eq!(d.choose(setting("ui.theme"), "dark"), Effect::None);
        assert_eq!(
            d.reset(Command::ClosePane),
            Effect::Bind {
                command: Command::ClosePane,
                keys: None
            }
        );
    }

    #[test]
    fn reload_keeps_the_open_draft() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        focus_on(&mut d, "composer.file_ref", &keymap);
        d.key(&typed("x"), None, &keymap);
        let mut edited = Settings::default();
        edited.ui.diff_wrap = false;
        d.reload(Ok(edited));
        assert_eq!(d.shown(setting("composer.file_ref")), "@{path}x");
        assert_eq!(d.shown(setting("ui.diff_wrap")), "false");
    }

    #[test]
    fn keyboard_search_filters_by_title_and_by_shortcut() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Keyboard);
        d.click(Focus::Search, &keymap);
        for c in ["t", "h", "e", "m", "e"] {
            d.key(&typed(c), None, &keymap);
        }
        assert_eq!(
            d.rows(&keymap),
            vec![
                Row::Binding(Command::ToggleTheme),
                Row::Binding(Command::SelectTheme)
            ]
        );
        d.search = Input::from("ctrl+,");
        assert_eq!(d.rows(&keymap), vec![Row::Binding(Command::OpenSettings)]);
    }

    #[test]
    fn the_font_pick_lists_default_first_and_filters() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        focus_on(&mut d, "ui.font_family", &keymap);
        d.key(&key("enter"), None, &keymap);
        assert_eq!(d.list_choices(), vec!["", "Inter", "JetBrains Mono"]);
        for c in ["m", "o", "n"] {
            d.key(&typed(c), None, &keymap);
        }
        assert_eq!(d.list_choices(), vec!["JetBrains Mono"]);
        assert_eq!(
            d.key(&key("enter"), None, &keymap),
            Effect::Write {
                setting: setting("ui.font_family"),
                text: "JetBrains Mono".into()
            }
        );
        assert!(d.list_pick.is_none());
    }

    #[test]
    fn the_theme_pick_lists_the_names_and_filters() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        focus_on(&mut d, "ui.dark_theme", &keymap);
        d.key(&key("enter"), None, &keymap);
        assert_eq!(
            d.list_choices().len(),
            mkrew_core::settings::THEME_NAMES.len(),
            "every name, no Default row"
        );
        for c in ["d", "r", "a", "c"] {
            d.key(&typed(c), None, &keymap);
        }
        assert_eq!(d.list_choices(), vec!["Dracula"]);
        assert_eq!(
            d.key(&key("enter"), None, &keymap),
            Effect::Write {
                setting: setting("ui.dark_theme"),
                text: "Dracula".into()
            }
        );
        assert!(d.list_pick.is_none());
    }

    /// Review finding: a click on a choice row (its label, or the selected segment) moved it
    /// to the next choice; only a click on another segment, Enter or Space changes it.
    #[test]
    fn a_click_on_a_choice_row_only_focuses_it() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Settings(Page::Appearance));
        let index = d
            .rows(&keymap)
            .iter()
            .position(|row| matches!(row, Row::Setting(s) if s.id() == "ui.theme"))
            .unwrap();
        assert_eq!(d.click(Focus::Row(index), &keymap), Effect::None);
        assert_eq!(d.focus, Focus::Row(index));
    }

    /// Review finding: any key was captured, so Enter or Tab (to move on) became a global
    /// binding that stole that key from the terminal.
    #[test]
    fn a_plain_key_is_not_captured_for_a_global_command() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Keyboard);
        d.click(Focus::Row(0), &keymap);
        assert_eq!(d.capture, Some(Command::AddWorkspace));
        assert_eq!(d.key(&key("enter"), None, &keymap), Effect::None);
        assert_eq!(d.capture, None);
        assert!(d.errors.contains_key("add_workspace"), "the row says why");
        // A key with Ctrl / Alt / Win, or a function key, is fine.
        d.click(Focus::Row(0), &keymap);
        assert_eq!(
            d.key(&key("f5"), None, &keymap),
            Effect::Bind {
                command: Command::AddWorkspace,
                keys: Some("f5".into())
            }
        );
        // A command that only works in a view (Git here) takes a plain key.
        d.capture = Some(Command::GitStage);
        assert_eq!(
            d.key(&key("x"), None, &keymap),
            Effect::Bind {
                command: Command::GitStage,
                keys: Some("x".into())
            }
        );
    }

    #[test]
    fn a_duplicate_names_the_other_command() {
        let error = KeymapError::Duplicate {
            command: "close_pane".into(),
            keys: "ctrl-shift-k".into(),
            other: "add_workspace".into(),
        };
        assert_eq!(
            binding_error(&error),
            format!(
                "Ctrl+Shift+K is used by \"{}\"",
                palette::title(Command::AddWorkspace)
            )
        );
    }

    #[test]
    fn tab_leaves_the_page_list_and_rows_at_their_ends() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        assert!(
            d.chain_edge(true, &keymap),
            "Shift+Tab from the page list leaves"
        );
        assert!(!d.chain_edge(false, &keymap));
        let last = d.rows(&keymap).len() - 1;
        for _ in 0..=last + 1 {
            d.key(&key("tab"), None, &keymap);
        }
        assert_eq!(d.focus, Focus::Row(last));
        assert!(d.chain_edge(false, &keymap), "Tab from the last row leaves");
        assert!(!d.chain_edge(true, &keymap));
        d.enter(true, &keymap);
        assert_eq!(d.focus, Focus::Tabs, "Tab from the last button");
        d.enter(false, &keymap);
        assert_eq!(d.focus, Focus::Row(last), "Shift+Tab from the first button");
        // A shortcut being captured keeps Tab.
        d.set_tab(Tab::Keyboard);
        d.click(Focus::Row(0), &keymap);
        assert!(d.capture.is_some());
        assert!(!d.chain_edge(false, &keymap) && !d.chain_edge(true, &keymap));
    }

    fn type_text(d: &mut SettingsDialog, text: &str, keymap: &Keymap) {
        for ch in text.chars() {
            d.key(&typed(&ch.to_string()), None, keymap);
        }
    }

    #[test]
    fn the_machines_page_has_no_rows_and_its_add_form_takes_typing_including_spaces() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Machines);
        assert!(d.rows(&keymap).is_empty());
        d.open_add();
        assert_eq!(d.focus, Focus::Add(Field::Name));
        type_text(&mut d, "Home PC", &keymap);
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Add(Field::Host));
        type_text(&mut d, "me@home", &keymap);
        // Enter in a field saves; the path is optional.
        assert_eq!(
            d.key(&key("enter"), None, &keymap),
            Effect::AddMachine(Machine {
                name: "Home PC".into(),
                host: "me@home".into(),
                mk: None,
            })
        );
        d.key(&key("tab"), None, &keymap);
        type_text(&mut d, "~/bin/mk", &keymap);
        let Effect::AddMachine(machine) = d.key(&key("enter"), None, &keymap) else {
            panic!("Enter saves");
        };
        assert_eq!(machine.mk.as_deref(), Some("~/bin/mk"));
    }

    #[test]
    fn a_refused_machine_keeps_the_form_with_its_message_and_clears_it_when_edited() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.open_add();
        d.add_refused(Invalid {
            field: Field::Host,
            message: "A host has no spaces.".into(),
        });
        assert_eq!(d.focus, Focus::Add(Field::Host));
        assert_eq!(
            d.add.as_ref().and_then(|form| form.invalid.as_ref()),
            Some(&Invalid {
                field: Field::Host,
                message: "A host has no spaces.".into()
            })
        );
        type_text(&mut d, "x", &keymap);
        assert_eq!(d.add.as_ref().unwrap().invalid, None);
        d.close_add();
        assert!(d.add.is_none());
        assert_eq!(d.focus, Focus::Tabs);
    }

    #[test]
    fn esc_closes_the_add_form_before_the_dialog_and_a_tab_change_drops_it() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.open_add();
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::None);
        assert!(d.add.is_none());
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::Close);
        d.open_add();
        d.set_tab(Tab::Keyboard);
        assert!(d.add.is_none());
    }

    #[test]
    fn tab_walks_the_add_fields_and_leaves_after_the_last() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Machines);
        d.key(&key("tab"), None, &keymap);
        assert!(
            d.chain_edge(false, &keymap),
            "no rows and no form: Tab leaves at once"
        );
        d.open_add();
        assert!(!d.chain_edge(false, &keymap));
        d.key(&key("tab"), None, &keymap);
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Add(Field::Mk));
        assert!(
            d.chain_edge(false, &keymap),
            "Tab from the last field leaves"
        );
        d.enter(false, &keymap);
        assert_eq!(d.focus, Focus::Add(Field::Mk), "Shift+Tab from the buttons");
        d.enter(true, &keymap);
        assert_eq!(d.focus, Focus::Tabs);
    }

    fn library(names: &[&str]) -> PromptLibrary {
        PromptLibrary {
            prompts: names
                .iter()
                .map(|name| Prompt {
                    name: (*name).into(),
                    title: (*name).into(),
                    body: String::new(),
                })
                .collect(),
            errors: Vec::new(),
        }
    }

    #[test]
    fn the_prompts_tab_asks_for_a_read_when_it_opens_and_has_no_setting_rows() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.prompts.stale = false;
        d.set_tab(Tab::Prompts);
        assert!(
            d.prompts.stale,
            "the folder is read again when the page opens"
        );
        assert!(d.rows(&keymap).is_empty());
        assert_eq!(Tab::Prompts.title(), "Prompts");
    }

    #[test]
    fn ctrl_n_and_ctrl_s_reach_the_shell_on_the_prompts_page_only() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        assert_eq!(
            d.key(&key("ctrl-s"), None, &keymap),
            Effect::None,
            "General page"
        );
        d.set_tab(Tab::Prompts);
        assert_eq!(
            d.key(&key("ctrl-n"), None, &keymap),
            Effect::Prompts(PromptAction::New)
        );
        assert_eq!(
            d.key(&key("ctrl-s"), None, &keymap),
            Effect::Prompts(PromptAction::Save)
        );
        assert_eq!(d.key(&key("ctrl-shift-n"), None, &keymap), Effect::None);
        assert_eq!(d.key(&key("alt-s"), None, &keymap), Effect::None);
        let win = |keys: &str| prompts_shortcut_for(&key(keys), Os::Windows);
        assert_eq!(win("ctrl-n"), Some(PromptAction::New));
        assert_eq!(win("ctrl-s"), Some(PromptAction::Save));
        assert_eq!(win("cmd-n"), None);
        assert_eq!(win("n"), None);
    }

    #[test]
    fn mac_prompts_page_keys_are_cmd_not_ctrl() {
        let key = |keys: &str| Keystroke::parse(keys).unwrap();
        let mac = |keys: &str| prompts_shortcut_for(&key(keys), Os::Mac);
        assert_eq!(mac("cmd-n"), Some(PromptAction::New));
        assert_eq!(mac("cmd-s"), Some(PromptAction::Save));
        assert_eq!(mac("ctrl-n"), None, "Ctrl+N is next-line in a field");
        assert_eq!(mac("ctrl-s"), None);
    }

    #[test]
    fn ctrl_n_does_nothing_on_the_prompts_page_while_a_query_is_shown() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.find = Input::from("font");
        assert_eq!(d.key(&key("ctrl-n"), None, &keymap), Effect::None);
        assert!(d.prompts.draft.is_none());
    }

    #[test]
    fn tab_walks_the_prompts_list_name_and_text_and_then_leaves() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_loaded(library(&["a", "b"]));
        d.key(&key("tab"), None, &keymap);
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Prompts(Spot::List));
        assert!(
            d.chain_edge(false, &keymap),
            "no prompt open: the list is the last stop"
        );
        d.prompts_new();
        assert_eq!(d.focus, Focus::Prompts(Spot::Name));
        assert!(!d.chain_edge(false, &keymap));
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Prompts(Spot::Body));
        assert!(d.chain_edge(false, &keymap));
        d.enter(false, &keymap);
        assert_eq!(
            d.focus,
            Focus::Prompts(Spot::Body),
            "Shift+Tab from the buttons"
        );
        d.enter(true, &keymap);
        assert_eq!(d.focus, Focus::Tabs, "Tab from the last button");
    }

    #[test]
    fn arrows_in_the_list_ask_for_the_neighbour_and_stop_at_the_ends() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_loaded(library(&["a", "b", "c"]));
        d.prompts_open("b", "text");
        d.focus = Focus::Prompts(Spot::List);
        assert_eq!(
            d.key(&key("down"), None, &keymap),
            Effect::Prompts(PromptAction::Open("c".into()))
        );
        assert_eq!(
            d.key(&key("up"), None, &keymap),
            Effect::Prompts(PromptAction::Open("a".into()))
        );
        d.prompts_open("c", "text");
        assert_eq!(d.key(&key("down"), None, &keymap), Effect::None);
        d.key(&key("enter"), None, &keymap);
        assert_eq!(
            d.focus,
            Focus::Prompts(Spot::Name),
            "Enter on the list goes to the editor"
        );
    }

    #[test]
    fn typing_goes_to_the_focused_field_spaces_included_and_enter_moves_on() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_new();
        type_text(&mut d, "my review", &keymap);
        assert_eq!(d.prompts.draft.as_ref().unwrap().name(), "my review");
        d.key(&key("enter"), None, &keymap);
        assert_eq!(d.focus, Focus::Prompts(Spot::Body));
        type_text(&mut d, "a", &keymap);
        d.key(&key("enter"), None, &keymap);
        type_text(&mut d, "b c", &keymap);
        assert_eq!(d.prompts.draft.as_ref().unwrap().body.text(), "a\nb c");
        assert_eq!(
            d.key(&key("ctrl-enter"), None, &keymap),
            Effect::Prompts(PromptAction::Save)
        );
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::Close);
    }

    #[test]
    fn a_pasted_name_keeps_its_first_line_and_a_pasted_text_keeps_every_line() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_new();
        d.key(&key("ctrl-v"), Some("first\nsecond"), &keymap);
        assert_eq!(d.prompts.draft.as_ref().unwrap().name(), "first");
        d.key(&key("tab"), None, &keymap);
        d.key(&key("ctrl-v"), Some("one\r\ntwo"), &keymap);
        assert_eq!(d.prompts.draft.as_ref().unwrap().body.text(), "one\ntwo");
    }

    #[test]
    fn editing_the_name_clears_its_refusal_and_typing_names_the_focused_text() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_new();
        d.prompts.draft.as_mut().unwrap().name_error =
            Some("A name cannot start with a dot.".into());
        type_text(&mut d, "x", &keymap);
        assert_eq!(d.prompts.draft.as_ref().unwrap().name_error, None);
        assert_eq!(d.typing().map(|input| input.as_str()), Some("x"));
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.typing().map(|input| input.as_str()), Some(""));
        d.focus = Focus::Prompts(Spot::List);
        assert!(d.typing().is_none());
    }

    #[test]
    fn a_file_deleted_outside_closes_a_clean_draft_and_hands_the_keyboard_to_the_list() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_loaded(library(&["a", "b"]));
        d.prompts_open("a", "x");
        d.focus = Focus::Prompts(Spot::Body);
        d.prompts_loaded(library(&["b"]));
        assert!(d.prompts.draft.is_none());
        assert_eq!(d.focus, Focus::Prompts(Spot::List));
        // Typed text outlives its file.
        d.prompts_open("b", "x");
        d.focus = Focus::Prompts(Spot::Body);
        d.key(&typed("!"), None, &keymap);
        d.prompts_loaded(library(&[]));
        assert!(d.prompts.draft.is_some());
        assert_eq!(d.focus, Focus::Prompts(Spot::Body));
        d.prompts_deleted();
        assert_eq!(d.focus, Focus::Prompts(Spot::List));
    }

    #[test]
    fn a_refused_name_puts_the_keyboard_on_the_name_field() {
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_new();
        d.focus = Focus::Prompts(Spot::Body);
        // An empty name is refused before the folder is touched.
        let dir = tempfile::tempdir().unwrap();
        let written = Write::Create {
            name: String::new(),
            text: String::new(),
        }
        .run(dir.path());
        assert!(matches!(
            written.result,
            Err(PromptError::Name(NameError::Empty))
        ));
        assert!(!d.prompts_written(written));
        assert_eq!(d.focus, Focus::Prompts(Spot::Name));
        assert_eq!(
            d.prompts.draft.as_ref().unwrap().name_error.as_deref(),
            Some("Give the prompt a name.")
        );
    }

    #[test]
    fn switching_tabs_keeps_an_edited_draft() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_new();
        type_text(&mut d, "idea", &keymap);
        d.set_tab(Tab::Keyboard);
        d.set_tab(Tab::Prompts);
        assert_eq!(d.prompts.draft.as_ref().unwrap().name(), "idea");
        assert!(d.prompts.is_dirty());
    }

    #[test]
    fn a_save_that_leaves_newer_keystrokes_unsaved_does_not_count_as_saved() {
        let mut d = dialog();
        d.set_tab(Tab::Prompts);
        d.prompts_new();
        d.prompts.draft.as_mut().unwrap().name.insert("idea");
        let dir = tempfile::tempdir().unwrap();
        let written = d
            .prompts
            .draft
            .as_ref()
            .unwrap()
            .write()
            .unwrap()
            .run(dir.path());
        // A key typed after the write was taken.
        d.prompts.draft.as_mut().unwrap().body.insert("more");
        assert!(!d.prompts_written(written), "the file lacks the newer text");
        assert!(d.prompts.stale, "the folder changed all the same");
        assert!(d.prompts.is_dirty());
    }

    #[test]
    fn the_page_list_follows_the_navigation_groups() {
        let all = Tab::all();
        let titles: Vec<&str> = all.iter().map(|t| t.title()).collect();
        assert_eq!(
            titles,
            [
                "General",
                "Appearance",
                "Notifications",
                "Voice",
                "Features",
                "Jira",
                "Phone",
                "Machines",
                "Pull requests",
                "Keyboard",
                "Prompts"
            ]
        );
        assert_eq!(
            NAV.map(|(title, _)| title),
            ["App", "Integrations", "Input"]
        );
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Keyboard);
        d.key(&key("down"), None, &keymap);
        assert_eq!(d.tab, Tab::Prompts, "Down from Keyboard");
    }

    #[test]
    fn the_limits_chip_opens_the_first_page_of_the_integrations_group() {
        let (title, tabs) = NAV[1];
        assert_eq!(title, "Integrations");
        assert_eq!(tabs[0], INTEGRATIONS_TAB);
    }

    #[test]
    fn search_matches_label_help_key_and_page() {
        let ids = |q: &str| -> Vec<String> { search(q).iter().map(|h| h.setting.id()).collect() };
        assert!(
            ids("keep the pc").contains(&"awake.keep_awake".to_owned()),
            "label"
        );
        assert!(
            ids("tailnet").contains(&"web.enabled".to_owned()),
            "help only"
        );
        assert!(
            ids("follow_debounce").contains(&"zed.follow_debounce_ms".to_owned()),
            "key"
        );
        let jira = ids("jira");
        for s in SETTINGS.iter().filter(|s| s.page == Page::Jira) {
            assert!(jira.contains(&s.id()), "page name finds {}", s.id());
        }
    }

    #[test]
    fn a_label_match_ranks_above_a_help_only_match() {
        for query in ["theme", "font", "notif", "size", "wrap", "zed", "api"] {
            let hits = search(query);
            assert!(!hits.is_empty(), "{query}");
            let first_help_only = hits.iter().position(|h| h.label_ranges.is_empty());
            if let Some(at) = first_help_only {
                assert!(
                    hits[at..].iter().all(|h| h.label_ranges.is_empty()),
                    "{query}: a label match follows a help-only match"
                );
            }
            assert!(
                !hits[0].label_ranges.is_empty(),
                "{query}: the matched chars are marked"
            );
            for tier in [true, false] {
                let scores: Vec<i64> = hits
                    .iter()
                    .filter(|h| h.label_ranges.is_empty() != tier)
                    .map(|h| h.score)
                    .collect();
                assert!(
                    scores.windows(2).all(|w| w[0] >= w[1]),
                    "{query}: scores rise within a tier"
                );
            }
        }
    }

    #[test]
    fn esc_clears_the_query_before_it_closes_the_machines_add_form() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.open_add();
        d.key(&key("tab"), None, &keymap);
        type_text(&mut d, "box1", &keymap);
        d.key(&key("ctrl-f"), None, &keymap);
        type_text(&mut d, "theme", &keymap);
        assert!(d.searching());
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::None);
        assert!(d.find.is_empty(), "query cleared first");
        let form = d.add.as_ref().expect("the Add form stays open");
        assert_eq!(form.host.to_string(), "box1");
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::None);
        assert!(d.add.is_none(), "then the form closes");
    }

    #[test]
    fn hidden_settings_are_never_listed_and_no_match_is_empty() {
        for query in ["sidebar", "inspector_width", "right_panel", "md_split"] {
            assert!(search(query).iter().all(|h| !h.setting.hidden), "{query}");
        }
        assert!(search("zzzzqq").is_empty());
    }

    #[test]
    fn a_blank_query_shows_the_page_rows() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        let page = d.rows(&keymap);
        d.find = Input::from("   ".to_owned());
        assert_eq!(d.rows(&keymap), page);
        assert!(d.hits().is_empty());
        assert!(
            d.dimmed_tabs().is_empty(),
            "nothing is dimmed without a query"
        );
        assert_eq!(d.heading(), "General");
    }

    #[test]
    fn a_query_lists_matches_of_every_page_and_dims_the_pages_without_one() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.key(&key("ctrl-f"), None, &keymap);
        assert_eq!(d.focus, Focus::Find);
        type_text(&mut d, "keepthepc", &keymap);
        let rows = d.rows(&keymap);
        assert!(rows.iter().any(|r| r.id() == "awake.keep_awake"));
        assert_eq!(d.heading(), "Search results");
        let dimmed = d.dimmed_tabs();
        for never_searched in [
            Tab::Keyboard,
            Tab::Machines,
            Tab::PullRequests,
            Tab::Prompts,
        ] {
            assert!(dimmed.contains(&never_searched));
        }
        assert!(!dimmed.contains(&Tab::Settings(Page::General)));
    }

    #[test]
    fn esc_restores_a_draft_then_clears_the_search_then_closes() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.key(&key("ctrl-f"), None, &keymap);
        type_text(&mut d, "followinzed", &keymap);
        d.key(&key("down"), None, &keymap);
        assert!(matches!(d.focus, Focus::Row(0)));
        d.key(&typed("9"), None, &keymap);
        assert_eq!(
            d.key(&key("escape"), None, &keymap),
            Effect::None,
            "draft restored"
        );
        assert!(!d.find.is_empty());
        assert_eq!(
            d.key(&key("escape"), None, &keymap),
            Effect::None,
            "search cleared"
        );
        assert!(d.find.is_empty());
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::Close);
    }

    #[test]
    fn tab_visits_the_search_box_between_the_page_list_and_the_rows() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Find);
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Row(0));
        assert!(!d.chain_edge(true, &keymap));
        d.set_tab(Tab::Machines);
        d.key(&key("tab"), None, &keymap);
        assert_eq!(d.focus, Focus::Find);
        assert!(
            d.chain_edge(false, &keymap),
            "Machines has no rows after the box"
        );
    }

    #[test]
    fn rows_group_into_cards_and_each_result_is_its_own_card() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Settings(Page::Appearance));
        let rows = d.rows(&keymap);
        let groups = grouped(&rows, false);
        let titles: Vec<&str> = groups.iter().map(|g| g.title).collect();
        assert_eq!(titles, ["Theme", "Fonts", "Diffs", "Markdown"]);
        let indices: Vec<usize> = groups
            .iter()
            .flat_map(|g| g.rows.iter().map(|(i, _)| *i))
            .collect();
        assert_eq!(indices, (0..rows.len()).collect::<Vec<_>>());
        assert_eq!(grouped(&rows, true).len(), rows.len());
        d.set_tab(Tab::Keyboard);
        let keys = d.rows(&keymap);
        assert_eq!(
            grouped(&keys, false).len(),
            keys.len(),
            "shortcuts stay flat"
        );
        assert_eq!(d.group_of(0, &keymap), 0);
    }
}
