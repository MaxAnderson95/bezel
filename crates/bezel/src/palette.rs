//! The command palette (⌘K): what typing matches, in the order Open, Saved, New host and
//! Manage, and what Return, ⌘Return and ⌥Return do with the selection. With no Tab open the
//! Main window's panel shows the same search field inline.

use std::collections::HashMap;

use bezel_core::address::Address;
use bezel_core::library::{ConnectionId, Snapshot};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use rune_kit::{Keybind, Kit, TextInput};
use rune_theme_opencode::icons;

use crate::app::{Bezel, Opening, Screen, Session, SessionId};
use crate::manage::{Sheet, host_text};
use crate::windows::Window;

#[derive(Default)]
pub struct Palette {
    /// Floating over the window; the inline field in an empty Main window needs no opening.
    pub open: bool,
    pub query: TextEdit,
    pub selected: usize,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Open,
    Saved,
    NewHost,
    Manage,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Open => "Open",
            Section::Saved => "Saved",
            Section::NewHost => "New host",
            Section::Manage => "Manage",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Open(SessionId),
    Saved(ConnectionId),
    NewHost(String),
    Edit(ConnectionId),
    Credentials,
    Settings,
}

impl Item {
    fn key(&self) -> String {
        match self {
            Self::Open(id) => format!("palette-open-{id}"),
            Self::Saved(id) => format!("palette-saved-{id}"),
            Self::Edit(id) => format!("palette-edit-{id}"),
            Self::NewHost(_) => "palette-new-host".into(),
            Self::Credentials => "palette-credentials".into(),
            Self::Settings => "palette-settings".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub section: Section,
    pub item: Item,
    pub title: String,
    pub detail: String,
}

/// How the selection was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Return: open in a new Tab, or switch to it.
    Return,
    /// ⌘Return: open in a Session window.
    Command,
    /// ⌥Return: edit a Saved Connection or New host, or open another Session of an open one.
    Option,
}

impl How {
    fn of(event: &KeyEvent) -> Self {
        if event.mods.cmd {
            How::Command
        } else if event.mods.alt {
            How::Option
        } else {
            How::Return
        }
    }
}

/// What `query` matches, section by section. An empty query lists the open Sessions and every
/// Connection; Edit items and a New host need something typed.
pub fn rows(query: &str, sessions: &[Session], library: Option<&Snapshot>) -> Vec<Row> {
    let typed = query.trim();
    let needle = typed.to_lowercase();
    let hit = |texts: &[&str]| needle.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&needle));
    let mut rows = Vec::new();
    // A Session that ended isn't open; its Connection's Saved row starts it again.
    for session in sessions.iter().filter(|s| !matches!(s.screen, Screen::Ended(_))) {
        let host = &session.to.address.host;
        if hit(&[&session.to.name, host]) {
            rows.push(Row {
                section: Section::Open,
                item: Item::Open(session.id),
                title: session.to.name.clone(),
                detail: match session.place.is_tab() {
                    true => host.clone(),
                    false => format!("{host} · Session window"),
                },
            });
        }
    }
    let mut saved: Vec<_> = library
        .map(|l| l.connections.iter().filter(|c| hit(&[&c.name, &c.host])).collect())
        .unwrap_or_default();
    saved.sort_by_cached_key(|c| c.name.to_lowercase());
    // A single match or Credential needs at most one pass without an index.
    let names = library.filter(|l| saved.len() > 1 && l.credentials.len() > 1).map(|l| {
        let mut names = HashMap::with_capacity(l.credentials.len());
        for credential in &l.credentials {
            // Snapshot::credential returns the first duplicate in a hand-edited Library.
            names.entry(&credential.id).or_insert(credential.name.as_str());
        }
        names
    });
    for connection in &saved {
        let credential = match &names {
            Some(names) => connection.credential.as_ref().and_then(|id| names.get(id).copied()),
            None => library
                .and_then(|l| l.credential_of(connection))
                .map(|c| c.name.as_str()),
        }
        .unwrap_or("Ask each time");
        rows.push(Row {
            section: Section::Saved,
            item: Item::Saved(connection.id.clone()),
            title: connection.name.clone(),
            detail: format!("{} · {credential}", host_text(connection)),
        });
    }
    if !typed.is_empty() {
        rows.push(Row {
            section: Section::NewHost,
            item: Item::NewHost(typed.to_owned()),
            title: format!("Connect to \u{201c}{typed}\u{201d}"),
            detail: String::new(),
        });
        for connection in &saved {
            rows.push(Row {
                section: Section::Manage,
                item: Item::Edit(connection.id.clone()),
                title: format!("Edit {}…", connection.name),
                detail: String::new(),
            });
        }
    }
    if library.is_some() {
        for (item, title) in [(Item::Credentials, "Credentials…"), (Item::Settings, "Settings…")] {
            if hit(&[title]) {
                rows.push(Row {
                    section: Section::Manage,
                    item,
                    title: title.into(),
                    detail: String::new(),
                });
            }
        }
    }
    rows
}

impl Bezel {
    fn palette_rows(&self) -> Vec<Row> {
        rows(&self.here.palette.query.text, &self.sessions, self.library.ready())
    }

    /// ⌘K: the floating palette over this window, or the Main window's inline field when it
    /// shows no Tab.
    pub fn open_palette(&mut self, tx: &mut Tx) {
        self.list.dismiss();
        let inline = self.here.window == Window::Main && self.active.is_none() && !self.settings.open;
        let palette = &mut self.here.palette;
        palette.open = !inline;
        palette.query = TextEdit::default();
        palette.query.focused = true;
        palette.selected = 0;
        palette.error = None;
        tx.focus("palette-input", false);
    }

    pub fn close_palette(&mut self) {
        let palette = &mut self.here.palette;
        palette.open = false;
        palette.query = TextEdit::default();
        palette.selected = 0;
        palette.error = None;
    }

    /// Keys in the palette's field: arrows move the selection, Return and its modifiers choose.
    pub fn palette_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.key == Key::Escape && !self.here.palette.open {
            self.close_palette();
            return true;
        }
        if !self.palette_shows_rows() {
            return false;
        }
        if event.key == Key::Enter {
            self.choose(self.here.palette.selected, How::of(event));
            return true;
        }
        if !matches!(event.key, Key::Up | Key::Down) {
            return false;
        }
        let rows = self.palette_rows();
        let count = rows.len();
        let palette = &mut self.here.palette;
        match event.key {
            Key::Down if count > 0 => palette.selected = (palette.selected + 1) % count,
            Key::Up if count > 0 => palette.selected = (palette.selected + count - 1) % count,
            _ => return false,
        }
        tx.scroll_into_view_in("palette-scroll", rows[palette.selected].item.key());
        true
    }

    /// The floating palette always lists its matches; the inline field only once something is
    /// typed, and until then has nothing to choose.
    fn palette_shows_rows(&self) -> bool {
        self.here.palette.open || !self.here.palette.query.text.trim().is_empty()
    }

    pub fn palette_edited(&mut self) {
        self.here.palette.selected = 0;
        self.here.palette.error = None;
    }

    /// Acts on the row at `index`.
    pub fn choose(&mut self, index: usize, how: How) {
        let Some(row) = self.palette_rows().into_iter().nth(index) else {
            return;
        };
        if let Item::NewHost(typed) = &row.item
            && let Err(e) = Address::parse(typed)
        {
            self.here.palette.error = Some(e.to_string());
            return;
        }
        self.close_palette();
        match (row.item, how) {
            (Item::Open(id), How::Return) => self.reveal(id),
            (Item::Open(id), How::Command) => match self.session(id).map(|s| s.place.is_tab()) {
                Some(true) => self.move_to_window(id, None),
                _ => self.reveal(id),
            },
            (Item::Open(id), How::Option) => self.open_another(id),
            (Item::Saved(id), How::Return) => self.open(&id, Opening::Tab, false),
            (Item::Saved(id), How::Command) => self.open(&id, Opening::Window, false),
            (Item::Saved(id), How::Option) | (Item::Edit(id), _) => {
                if self.ready_to_manage() {
                    self.edit_connection(&id);
                }
            }
            (Item::NewHost(typed), how) => {
                let Ok(address) = Address::parse(&typed) else { return };
                match how {
                    How::Return => {
                        let id = self.open_host(address, Opening::Tab);
                        self.reveal(id);
                    }
                    How::Command => {
                        self.open_host(address, Opening::Window);
                    }
                    How::Option if self.ready_to_manage() => {
                        self.new_connection(None);
                        if let Some(Sheet::Connection(form)) = &mut self.sheet {
                            form.host = TextEdit::new(typed);
                        }
                    }
                    How::Option => {}
                }
            }
            (Item::Credentials, _) => {
                if self.ready_to_manage() {
                    self.open_credentials(None);
                }
            }
            (Item::Settings, _) => self.open_settings(),
        }
    }

    /// Another Session of what the Session `id` is for, in a new Tab.
    pub fn open_another(&mut self, id: SessionId) {
        let Some(to) = self.session(id).map(|s| s.to.clone()) else {
            return;
        };
        match to.connection {
            Some(connection) => self.open(&connection, Opening::Tab, true),
            None => {
                let id = self.open_host(to.address, Opening::Tab);
                self.reveal(id);
            }
        }
    }
}

fn input(s: &Bezel, k: &Kit) -> El {
    let mut input = TextInput::new(&s.here.palette.query)
        .label("Connect or search")
        .placeholder("Search connections or type a host")
        .leading_icon(k.glyph.search)
        .large()
        .height(38.0)
        .width(None)
        .invalid(s.here.palette.error.is_some())
        .on_edit(|s: &mut Bezel| &mut s.here.palette.query)
        .on_change(|s: &mut Bezel, tx: &mut Tx| {
            s.palette_edited();
            tx.scroll_to_instant("palette-scroll", 0.0, 0.0);
        })
        .on_key(Bezel::palette_key);
    if !s.here.palette.open && s.here.palette.query.text.is_empty() {
        input = input.trailing(Keybind::new(&["⌘", "K"]).build(k));
    }
    input.build(k).key("palette-input")
}

/// The matches under the field, grouped by section, the selection highlighted.
fn list(s: &Bezel, rows: &[Row], k: &Kit) -> El {
    let mut list = col().key("palette-list").role("listbox").w_full().gap(2.0);
    let mut section = None;
    for (index, row) in rows.iter().enumerate() {
        if section != Some(row.section) {
            section = Some(row.section);
            list = list.child(
                text(row.section.title())
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted)
                    .px(8.0)
                    .pt(if index == 0 { 0.0 } else { 8.0 })
                    .pb(2.0),
            );
        }
        list = list.child(row_el(s, row, index, index == s.here.palette.selected, k));
    }
    if rows.is_empty() {
        list = list.child(text("No matches").font(k.ty.ui).color(k.c.text_faint).px(8.0).py(6.0));
    }
    list
}

fn row_el(s: &Bezel, entry: &Row, index: usize, selected: bool, k: &Kit) -> El {
    let glyph = match entry.item {
        Item::Open(_) | Item::Saved(_) => &icons::MONITOR,
        Item::NewHost(_) => &icons::ARROW_RIGHT,
        Item::Edit(_) => &icons::PENCIL_LINE,
        Item::Credentials => &icons::LOCK,
        Item::Settings => &icons::SETTINGS_GEAR,
    };
    let mut line = row()
        .key(entry.item.key())
        .role("option")
        .focus_selected(selected)
        .label(entry.title.clone())
        .w_full()
        .h(32.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .hover_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
        .child(match entry.item {
            Item::Open(id) if let Some(session) = s.session(id) => crate::tabs::dot(k, session),
            _ => rune::icon(glyph, 16.0).color(k.c.icon_muted),
        })
        .child(
            text(entry.title.clone())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .shrink()
                .truncate(),
        )
        .child(
            text(entry.detail.clone())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .grow(1.0)
                .shrink()
                .truncate(),
        )
        .on_press_tx(move |s: &mut Bezel, tx: &mut Tx| {
            let how = match tx.mods() {
                m if m.cmd => How::Command,
                m if m.alt => How::Option,
                _ => How::Return,
            };
            s.choose(index, how);
        });
    line = k.interactive(line);
    if selected {
        line = line.fill(k.c.pressed).child(Keybind::new(&["↵"]).build(k));
    }
    line
}

fn hints(k: &Kit, item: Option<&Item>) -> El {
    let hint = |keys: &[&str], what: &str| {
        row()
            .gap(6.0)
            .center_y()
            .child(Keybind::new(keys).build(k))
            .child(text(what.to_owned()).font(k.ty.small).color(k.c.text_muted))
    };
    let (action, option) = match item {
        Some(Item::Open(_)) => ("Switch", "Another tab"),
        Some(Item::Saved(_)) => ("Open", "Edit"),
        Some(Item::NewHost(_)) => ("Connect", "Save as connection"),
        _ => ("Open", ""),
    };
    let mut bar = row().w_full().gap(16.0).px(12.0).py(8.0).child(hint(&["↵"], action));
    if !option.is_empty() {
        bar = bar
            .child(hint(&["⌘", "↵"], "New window"))
            .child(hint(&["⌥", "↵"], option));
    }
    bar.child(el().grow(1.0)).child(hint(&["esc"], "Close"))
}

/// The floating palette over the window, with a scrim.
pub fn floating(s: &Bezel, k: &Kit, layer: &mut Vec<El>) {
    if !s.here.palette.open {
        return;
    }
    let rows = s.palette_rows();
    let mut body = col()
        .w_full()
        .min_h(0.0)
        .shrink()
        .gap(12.0)
        .padding(12.0)
        .child(input(s, k));
    if let Some(error) = &s.here.palette.error {
        body = body.child(text(error.clone()).font(k.ty.ui).color(k.c.danger.fg).px(4.0));
    }
    body = body.child(
        col()
            .key("palette-scroll")
            .w_full()
            .max_h(360.0)
            .min_h(0.0)
            .shrink()
            .scroll(Default::default())
            .child(list(s, &rows, k)),
    );
    let panel = k
        .elevate(
            col()
                .key("palette")
                .role("dialog")
                .label("Command palette")
                .w_full()
                .max_w(560.0)
                .shrink()
                .min_h(0.0)
                .radius(k.radius.lg)
                .fill(k.c.layer_01)
                .child(body)
                .child(el().w_full().h(1.0).fill(k.c.border_weak))
                .child(hints(k, rows.get(s.here.palette.selected).map(|r| &r.item)))
                .token_motion(k.motion.overlay),
            &k.elevation.overlay,
        )
        .modal(true, |s: &mut Bezel| s.close_palette());
    layer.push(
        el().key("palette-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(k.c.scrim)
            .token_motion(k.motion.overlay)
            .a11y_hidden(),
    );
    layer.push(
        col()
            .key("palette-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .px(16.0)
            .pt(40.0)
            .pb(12.0)
            .items_center()
            .child(panel),
    );
}

/// The empty Main window's connect box: the palette's field inline, its matches under it once
/// something is typed.
pub fn inline(s: &Bezel, k: &Kit) -> El {
    let field = input(s, k).on_mount(|s: &mut Bezel, tx: &mut Tx| {
        if s.sheet.is_none() && !s.list.overlay && !s.quitting {
            tx.focus("palette-input", false);
        }
    });
    let mut column = col()
        .key("connect-box")
        .w_full()
        .min_h(0.0)
        .shrink()
        .gap(8.0)
        .child(field);
    if let Some(error) = &s.here.palette.error {
        column = column.child(text(error.clone()).font(k.ty.ui).color(k.c.danger.fg));
    }
    if !s.here.palette.query.text.trim().is_empty() {
        column = column.child(
            col()
                .key("palette-scroll")
                .shrink()
                .w_full()
                .padding(4.0)
                .radius(k.radius.md)
                .fill(k.c.layer_01)
                .border(1.0, k.c.border_weak)
                .max_h(320.0)
                .min_h(0.0)
                .scroll(Default::default())
                .child(list(s, &s.palette_rows(), k)),
        );
    }
    column
}

#[cfg(test)]
mod tests {
    use bezel_core::library::{Connection, Credential};

    use super::*;
    use crate::app::{Destination, Phase, fixture_session};

    fn library() -> Snapshot {
        let connection = |id: &str, name: &str, credential: Option<&str>| Connection {
            id: id.into(),
            name: name.into(),
            host: format!("{name}.corp.lan"),
            port: 3389,
            credential: credential.map(Into::into),
            group: None,
        };
        Snapshot {
            credentials: vec![Credential {
                id: "c_admin".into(),
                name: "Domain admin".into(),
                username: r"CORP\admin".into(),
                password_updated: None,
            }],
            connections: vec![
                connection("n_fs01", "fs01", None),
                connection("n_dc02", "dc02", Some("c_admin")),
                connection("n_dc01", "dc01", Some("c_admin")),
            ],
            ..Snapshot::default()
        }
    }

    fn titles(rows: &[Row]) -> Vec<(Section, &str)> {
        rows.iter().map(|r| (r.section, r.title.as_str())).collect()
    }

    #[test]
    fn typing_matches_open_saved_new_host_then_manage() {
        let library = library();
        let open = fixture_session(
            1,
            Destination::connection(&library.connections[2]),
            Phase::Connecting,
            None,
        );
        let rows = rows("dc", &[open], Some(&library));
        assert_eq!(
            titles(&rows),
            vec![
                (Section::Open, "dc01"),
                (Section::Saved, "dc01"),
                (Section::Saved, "dc02"),
                (Section::NewHost, "Connect to \u{201c}dc\u{201d}"),
                (Section::Manage, "Edit dc01…"),
                (Section::Manage, "Edit dc02…"),
            ]
        );
        assert_eq!(rows[1].detail, "dc01.corp.lan · Domain admin");
    }

    #[test]
    fn a_host_matches_too_and_nothing_typed_lists_every_connection() {
        let library = library();
        let by_host = rows("FS01.CORP", &[], Some(&library));
        assert_eq!(by_host[0].item, Item::Saved("n_fs01".into()));
        assert_eq!(by_host[0].detail, "fs01.corp.lan · Ask each time");
        let all = rows("", &[], Some(&library));
        assert_eq!(
            titles(&all),
            vec![
                (Section::Saved, "dc01"),
                (Section::Saved, "dc02"),
                (Section::Saved, "fs01"),
                (Section::Manage, "Credentials…"),
                (Section::Manage, "Settings…"),
            ]
        );
    }

    #[test]
    fn saved_rows_use_the_first_credential_and_ask_for_missing_or_unassigned_ones() {
        let mut library = library();
        library.credentials.push(Credential {
            name: "Duplicate".into(),
            ..library.credentials[0].clone()
        });
        library.connections[1].credential = Some("c_missing".into());
        let all = rows("", &[], Some(&library));
        assert_eq!(all[0].detail, "dc01.corp.lan · Domain admin");
        assert_eq!(all[1].detail, "dc02.corp.lan · Ask each time");
        assert_eq!(all[2].detail, "fs01.corp.lan · Ask each time");
    }

    #[test]
    fn before_the_library_loads_only_open_sessions_and_new_hosts_match() {
        let rows = rows("10.0.0.5", &[], None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].item, Item::NewHost("10.0.0.5".into()));
    }
}
