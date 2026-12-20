//! The Main window's sidebar: alphabetical or saved custom order for Groups and Connections,
//! Ungrouped last, status dots, hover actions, context menus and dragging. The on-demand
//! presentation uses the same list without changing the desktop's size.

use std::rc::Rc;

use bezel_core::library::{ConnectionId, ConnectionList, GroupId, Section, SidebarSort, Snapshot};
use rune::{Cx, Drag, El, Key, KeyEvent, PointerPress, PopupItem, PopupMenu, TextEdit, Tx, col, el, row, text};
use rune_kit::shell::RowStatus;
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Sidebar, SidebarHeader, SidebarRow,
    TextInput,
};
use rune_theme_opencode::icons;

use crate::app::{Bezel, Dot, Library, Opening};
use crate::manage::{Delete, Dragged, DropSection, DropTargets, SidebarDrop, SidebarTargets};

pub const WIDTH: f32 = 224.0;

#[derive(Default)]
pub struct Browser {
    pub hidden: bool,
    pub overlay: bool,
    pub full_screen: bool,
    pub filter: TextEdit,
    cursor: usize,
}

impl Browser {
    pub fn reset(&mut self) {
        *self = Self {
            full_screen: self.full_screen,
            ..Default::default()
        };
    }

    pub fn dismiss(&mut self) {
        if self.overlay {
            let hidden = self.hidden;
            self.reset();
            self.hidden = hidden;
        }
    }

    fn sections<'a>(&self, snapshot: &'a Snapshot) -> Vec<Section<'a>> {
        let mut sections = snapshot.sections();
        let query = self.filter.text.trim().to_lowercase();
        if !query.is_empty() {
            sections.retain_mut(|section| {
                let group = section.group.map_or("Ungrouped", |g| &g.name);
                if !group.to_lowercase().contains(&query) {
                    section
                        .connections
                        .retain(|c| c.name.to_lowercase().contains(&query) || c.host.to_lowercase().contains(&query));
                }
                !section.connections.is_empty()
            });
        }
        sections
    }
}

impl Bezel {
    fn on_demand(&self) -> bool {
        self.library
            .ready()
            .is_some_and(|l| l.settings.connection_list == ConnectionList::OnDemand)
    }

    pub fn pinned(&self) -> bool {
        !self.on_demand() && !self.list.hidden
    }

    pub fn toggle_sidebar(&mut self) {
        self.show_main();
        if self.here.window != crate::windows::Window::Main {
            self.list.hidden = false;
            self.list.overlay = self.list.full_screen || self.on_demand();
        } else if self.list.overlay {
            self.list.dismiss();
        } else if self.list.full_screen || self.on_demand() {
            self.close_palette();
            self.list.overlay = true;
        } else {
            self.list.hidden = !self.list.hidden;
        }
    }

    fn filter_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if e.key == Key::Escape {
            if !self.list.filter.text.is_empty() {
                self.list.filter = TextEdit::default();
                self.list.cursor = 0;
                tx.focus("sidebar-search", false);
            } else {
                self.list.dismiss();
                if let Some(id) = self.active {
                    tx.focus(crate::view::desktop_key(id), false);
                } else {
                    tx.focus("palette-input", false);
                }
            }
            return true;
        }
        if !matches!(e.key, Key::Up | Key::Down | Key::Enter) {
            return false;
        }
        let Some(snapshot) = self.library.ready() else {
            return false;
        };
        let items: Vec<_> = self
            .list
            .sections(snapshot)
            .into_iter()
            .flat_map(|s| s.connections)
            .collect();
        if items.is_empty() {
            return true;
        }
        let n = items.len();
        let cursor = self.list.cursor.min(n - 1);
        if e.key == Key::Enter {
            let id = items[cursor].id.clone();
            self.open(&id, if e.mods.cmd { Opening::Window } else { Opening::Tab }, e.mods.alt);
            if let Some(id) = self.active {
                tx.focus(crate::view::desktop_key(id), false);
            }
        } else {
            self.list.cursor = if e.key == Key::Down {
                (cursor + 1) % n
            } else {
                (cursor + n - 1) % n
            };
            tx.scroll_into_view_in("sidebar-scroll", items[self.list.cursor].id.to_string());
        }
        true
    }
}

pub fn overlay(s: &Bezel, k: &Kit, cx: &Cx<Bezel>, layer: &mut Vec<El>) {
    if !s.list.overlay {
        return;
    }
    let panel = sidebar(s, k, cx)
        .role("dialog")
        .label("Connections")
        .modal(true, |s: &mut Bezel| s.list.dismiss())
        .on_key_preview(|s: &mut Bezel, e: &KeyEvent, tx: &mut Tx| match e.key {
            Key::Command('s' | '\u{13}' | 'k' | 't' | ',' | '1'..='9' | '[' | ']' | '{' | '}') => s.on_key(e, tx),
            _ => false,
        })
        .w(304.0)
        .pt(8.0)
        .radius(k.radius.lg)
        .fill(k.c.bg_base);
    layer.push(
        col()
            .key("connection-overlay")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(8.0)
            .pt(crate::tabs::TITLEBAR)
            .child(k.elevate(panel, &k.elevation.overlay)),
    );
}

pub fn sidebar(s: &Bezel, k: &Kit, cx: &Cx<Bezel>) -> El {
    let column = col().key("sidebar-column").w(WIDTH).h_full().min_h(0.0);
    let list = match &s.library {
        Library::Ready(snapshot) => connections(s, snapshot, k, cx),
        Library::Loading => Sidebar::new().child(faint(k, "Loading connections…")),
        Library::Failed(_) => Sidebar::new().child(faint(k, "Bezel can't read its data file")),
    };
    let custom = s
        .library
        .ready()
        .is_some_and(|s| s.settings.sidebar_sort == SidebarSort::Custom);
    let sort = Button::new(if custom { "Custom" } else { "A to Z" })
        .icon(&icons::SLIDERS)
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .disabled(s.library.ready().is_none())
        .on_press(Bezel::toggle_sidebar_sort)
        .build(k)
        .key("sidebar-sort")
        .help(if custom {
            "Sort alphabetically"
        } else {
            "Switch to custom order"
        })
        .label(if custom {
            "Custom order. Switch to alphabetical order"
        } else {
            "Alphabetical order. Switch to custom order"
        });
    let mut header = row()
        .w_full()
        .h(28.0)
        .pl(8.0)
        .gap(4.0)
        .center_y()
        .child(text("Connections").font(k.ty.ui_medium).color(k.c.text_base))
        .child(el().grow(1.0));
    if s.library
        .ready()
        .is_some_and(|l| !l.connections.is_empty() || !l.groups.is_empty())
    {
        header = header.child(sort);
    }
    header = header.child(add(s.library.ready().is_some(), k));
    if s.list.overlay {
        header = header.child(
            IconButton::new(&icons::CLOSE)
                .label("Close connections")
                .shortcut("Esc")
                .variant(IconButtonVariant::GhostMuted)
                .on_press(|s: &mut Bezel| s.list.dismiss())
                .build(k)
                .key("list-close"),
        );
    }
    column.child(
        list.label("Connections")
            .header(search(s, k))
            .header(header)
            .header_gap(8.0)
            .header_padding(0.0, 0.0)
            .footer(foot(s, k))
            .build(k),
    )
}

fn search(s: &Bezel, k: &Kit) -> El {
    let field = TextInput::new(&s.list.filter)
        .label("Filter connections")
        .placeholder("Filter connections")
        .leading_icon(k.glyph.search)
        .width(None)
        .on_edit(|s: &mut Bezel| &mut s.list.filter)
        .on_change(|s: &mut Bezel, tx: &mut Tx| {
            s.list.cursor = 0;
            tx.scroll_to_instant("sidebar-scroll", 0.0, 0.0);
        })
        .on_key(Bezel::filter_key);
    let field = if s.list.filter.text.is_empty() {
        field
    } else {
        field.clear_button().on_action(|s: &mut Bezel, tx: &mut Tx| {
            s.list.filter = TextEdit::default();
            s.list.cursor = 0;
            tx.focus("sidebar-search", false);
        })
    };
    let field = field.build(k).key("sidebar-search");
    if s.list.overlay {
        field.on_mount(|_: &mut Bezel, tx: &mut Tx| tx.focus("sidebar-search", false))
    } else {
        field
    }
}

fn faint(k: &Kit, message: &str) -> El {
    row().w_full().px(8.0).py(6.0).child(
        text(message.to_owned())
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    )
}

fn section_key(group: Option<&GroupId>) -> String {
    match group {
        Some(id) => format!("section-{id}"),
        None => "section-ungrouped".into(),
    }
}

fn connections(s: &Bezel, snapshot: &Snapshot, k: &Kit, cx: &Cx<Bezel>) -> Sidebar {
    let sections = s.list.sections(snapshot);
    if snapshot.connections.is_empty() && snapshot.groups.is_empty() {
        return Sidebar::new().child(faint(k, "No connections yet"));
    }
    if sections.is_empty() {
        return Sidebar::new().child(faint(k, "No matching connections"));
    }
    let targets: DropTargets = Rc::new(SidebarTargets {
        viewport: cx.window_layout("sidebar-scroll"),
        list: cx.window_layout("sidebar-list"),
        sections: sections
            .iter()
            .filter_map(|s| {
                let group = s.group.map(|g| g.id.clone());
                Some(DropSection {
                    rect: cx.window_layout(&section_key(group.as_ref()))?,
                    group,
                    connections: s
                        .connections
                        .iter()
                        .filter_map(|c| Some((c.id.clone(), cx.window_layout(c.id.as_str())?)))
                        .collect(),
                })
            })
            .collect(),
    });
    let mut list = Sidebar::new();
    let selected = if s.list.filter.focused {
        sections
            .iter()
            .flat_map(|s| &s.connections)
            .nth(s.list.cursor)
            .map(|c| &c.id)
    } else {
        s.current()
            .and_then(|id| s.session(id))
            .and_then(|s| s.to.connection.as_ref())
    };
    for (index, section) in sections.iter().enumerate() {
        list = list.child(section_el(s, snapshot, section, index, selected, &targets, k));
    }
    list
}

fn section_el(
    s: &Bezel,
    snapshot: &Snapshot,
    section: &Section<'_>,
    index: usize,
    selected: Option<&ConnectionId>,
    targets: &DropTargets,
    k: &Kit,
) -> El {
    let group = section.group.map(|g| g.id.clone());
    let title = section.group.map_or("Ungrouped", |g| g.name.as_str());
    let mut header = SidebarHeader::new(title).count(section.connections.len()).build(k);
    let custom = snapshot.settings.sidebar_sort == SidebarSort::Custom && s.list.filter.text.trim().is_empty();
    if let Some(id) = group.clone() {
        let count = snapshot.groups.len();
        let menu_id = id.clone();
        let targets = targets.clone();
        header = header.on_secondary_press(move |_: &mut Bezel, press: PointerPress, tx: &mut Tx| {
            group_menu(menu_id.clone(), index, count, custom, press, tx)
        });
        if custom {
            header = header.on_drag(move |s: &mut Bezel, d: &mut Drag, tx: &mut Tx| {
                s.drag(Dragged::Group(id.clone()), d, &targets, tx)
            });
        }
    }
    let mut column = col()
        .key(section_key(group.as_ref()))
        .role("group")
        .label(title.to_owned())
        .w_full()
        .gap(2.0)
        .pb(8.0)
        .child(header);
    let drop = s.dragging.as_ref().and_then(|d| d.target.as_ref()).filter(|_| custom);
    if matches!(drop, Some(SidebarDrop::Group { before }) if *before == group) {
        column = column.child(drop_line(k).absolute(0.0, 0.0));
    }
    for connection in &section.connections {
        let mut item = connection_row(s, connection, selected == Some(&connection.id), targets, k);
        if matches!(drop, Some(SidebarDrop::Connection { group: target, before: Some(before) }) if target == &group && before == &connection.id)
        {
            item = item.child(drop_line(k).absolute(0.0, -1.0));
        }
        column = column.child(item);
    }
    if matches!(drop, Some(SidebarDrop::Connection { group: target, before: None }) if target == &group) {
        column = column.child(drop_line(k).pin(Some(0.0), None, Some(0.0), Some(6.0)));
    }
    if group.is_some()
        && targets.sections.last().is_some_and(|last| last.group == group)
        && matches!(drop, Some(SidebarDrop::Group { before: None }))
    {
        column = column.child(drop_line(k).pin(Some(0.0), None, Some(0.0), Some(0.0)));
    }
    match (&s.dragging, group) {
        (Some(d), Some(group)) if d.item == Dragged::Group(group.clone()) => {
            k.elevate(column.offset(d.dx, d.dy).raise().fill(k.c.bg_deep), &k.elevation.raised)
        }
        _ => column,
    }
}

fn drop_line(k: &Kit) -> El {
    el().key("drop-line")
        .w_full()
        .h(2.0)
        .fill(k.c.border_focus)
        .a11y_hidden()
}

fn connection_row(
    s: &Bezel,
    connection: &bezel_core::library::Connection,
    selected: bool,
    targets: &DropTargets,
    k: &Kit,
) -> El {
    let id = &connection.id;
    let dot = s.dot(id);
    let (window, edit) = (id.clone(), id.clone());
    // Pointer only, as the kit's row close button: the list's arrows step through rows.
    let action = |glyph: &'static rune::Icon, label: &str, key: &'static str| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(label.to_owned())
            .build(k)
            .key(key)
            .focusable(false)
    };
    let actions = row()
        .key("actions")
        .gap(2.0)
        .group_opacity(0.0, 1.0)
        .child(
            action(&icons::SQUARE_ARROW_TOP_RIGHT, "Open in new window", "window")
                .on_press(move |s: &mut Bezel| s.open(&window, Opening::Window, false)),
        )
        .child(action(&icons::PENCIL_LINE, "Edit", "edit").on_press(move |s: &mut Bezel| s.edit_connection(&edit)));
    let host = crate::manage::host_text(connection);
    let mut sidebar_row = SidebarRow::new(&connection.name)
        .icon(&icons::MONITOR)
        .selected(selected)
        .title_style(if selected { k.ty.ui_medium } else { k.ty.ui })
        .trailing(actions);
    if s.list.overlay || !s.list.filter.text.trim().is_empty() {
        sidebar_row = sidebar_row.subtitle(&host).subtitle_color(k.c.text_muted);
    }
    if let Some(dot) = dot {
        let color = match dot {
            Dot::Connected => k.c.success.icon,
            Dot::Connecting => k.c.warning.icon,
        };
        sidebar_row = sidebar_row.status(RowStatus::Other(el().size(7.0, 7.0).radius(3.5).fill(color)));
    }
    let (open, menu, drag) = (id.clone(), id.clone(), id.clone());
    let targets = targets.clone();
    let mut built = sidebar_row
        // ⌥-click opens another Session of a Connection that is already open.
        .on_select(move |s: &mut Bezel, tx: &mut Tx| {
            s.open(&open, Opening::Tab, tx.mods().alt);
            if let Some(id) = s.active {
                tx.focus(crate::view::desktop_key(id), false);
            }
        })
        .build(k)
        .key(id.to_string())
        .help(format!("{} · {host}", connection.name))
        .on_secondary_press(move |s: &mut Bezel, press: PointerPress, tx: &mut Tx| {
            let Some(snapshot) = s.library.ready() else { return };
            let Some(connection) = snapshot.connection(&menu) else {
                return;
            };
            let id = menu.clone();
            let groups: Vec<_> = snapshot.groups.iter().map(|g| (g.id.clone(), g.name.clone())).collect();
            tx.popup_menu(
                connection_menu(&groups, connection.group.as_ref()),
                press,
                move |s: &mut Bezel, picked, _| on_connection_menu(s, id, &groups, picked),
            );
        });
    // A filtered gap doesn't tell us which hidden neighbour to insert before.
    if s.list.filter.text.trim().is_empty() {
        built = built.on_drag(move |s: &mut Bezel, d: &mut Drag, tx: &mut Tx| {
            s.drag(Dragged::Connection(drag.clone()), d, &targets, tx)
        });
    }
    match &s.dragging {
        Some(d) if d.item == Dragged::Connection(id.clone()) => {
            k.elevate(built.offset(d.dx, d.dy).raise().fill(k.c.pressed), &k.elevation.raised)
        }
        _ => built,
    }
}

/// A Connection's context menu. Items for Groups are named by their place in `groups`.
fn connection_menu(groups: &[(GroupId, String)], current: Option<&GroupId>) -> PopupMenu {
    let move_to = groups.iter().enumerate().fold(
        PopupMenu::new().item(PopupItem::new("ungroup", "Ungrouped").checked(current.is_none())),
        |menu, (i, (group, name))| {
            menu.item(PopupItem::new(format!("move-{i}"), name.clone()).checked(current == Some(group)))
        },
    );
    PopupMenu::new()
        .item(PopupItem::new("open", "Open"))
        .item(PopupItem::new("another", "Open another tab"))
        .item(PopupItem::new("window", "Open in new window"))
        .separator()
        .item(PopupItem::new("edit", "Edit…"))
        .item(PopupItem::new("duplicate", "Duplicate"))
        .submenu("Move to group", move_to)
        .separator()
        .item(PopupItem::new("delete", "Delete…"))
}

fn on_connection_menu(s: &mut Bezel, id: ConnectionId, groups: &[(GroupId, String)], picked: Option<&str>) {
    match picked {
        Some("open") => s.open(&id, Opening::Tab, false),
        Some("another") => s.open(&id, Opening::Tab, true),
        Some("window") => s.open(&id, Opening::Window, false),
        Some("edit") => s.edit_connection(&id),
        Some("duplicate") => s.duplicate_connection(&id),
        Some("delete") => s.ask_delete(Delete::Connection(id)),
        Some("ungroup") => s.move_connection(id, None),
        Some(other) => {
            let group = other
                .strip_prefix("move-")
                .and_then(|i| groups.get(i.parse::<usize>().ok()?));
            if let Some((group, _)) = group {
                s.move_connection(id, Some(group.clone()));
            }
        }
        None => {}
    }
}

fn group_menu(id: GroupId, index: usize, count: usize, custom: bool, press: PointerPress, tx: &mut Tx) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("new", "New connection…"))
        .item(PopupItem::new("rename", "Rename…"))
        .item(PopupItem::new("up", "Move up").enabled(custom && index > 0))
        .item(PopupItem::new("down", "Move down").enabled(custom && index + 1 < count))
        .separator()
        .item(PopupItem::new("delete", "Delete…"));
    tx.popup_menu(menu, press, move |s: &mut Bezel, picked, _| match picked {
        Some("new") => s.new_connection(Some(id)),
        Some("rename") => s.rename_group(&id),
        Some("up") => s.step_group(&id, -1),
        Some("down") => s.step_group(&id, 1),
        Some("delete") => s.ask_delete(Delete::Group(id)),
        _ => {}
    });
}

fn foot(s: &Bezel, k: &Kit) -> El {
    let ready = s.library.ready().is_some();
    let link = |label: &'static str, key: &'static str, act: fn(&mut Bezel)| {
        Button::new(label)
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .disabled(!ready)
            .on_press(act)
            .build(k)
            .key(key)
    };
    let settings = IconButton::new(&icons::SETTINGS_GEAR)
        .variant(if s.settings.open {
            IconButtonVariant::Ghost
        } else {
            IconButtonVariant::GhostMuted
        })
        .control_size(ControlSize::Small)
        .label("Settings")
        .shortcut("⌘,")
        .disabled(!ready)
        .on_press(Bezel::open_settings)
        .build(k)
        .key("sidebar-settings");
    let settings = if s.settings.open {
        settings.fill(k.c.pressed)
    } else {
        settings
    };
    col()
        .w_full()
        .gap(6.0)
        .child(el().w_full().h(1.0).fill(k.c.border_weak))
        .child(
            row()
                .w_full()
                .center_y()
                .child(link("Credentials", "sidebar-credentials", |s| s.open_credentials(None)))
                .child(link("Certificates", "sidebar-certificates", Bezel::open_certificates))
                .child(el().grow(1.0))
                .child(settings),
        )
}

fn add(ready: bool, k: &Kit) -> El {
    IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Add connection or group")
        .disabled(!ready)
        .on_press_tx(|_: &mut Bezel, tx: &mut Tx| {
            let menu = PopupMenu::new()
                .item(PopupItem::new("connection", "New connection…"))
                .item(PopupItem::new("group", "New group…"));
            tx.popup_menu(menu, "sidebar-add", |s: &mut Bezel, picked, _| match picked {
                Some("connection") => s.new_connection(None),
                Some("group") => s.new_group(),
                _ => {}
            });
        })
        .build(k)
        .key("sidebar-add")
}
