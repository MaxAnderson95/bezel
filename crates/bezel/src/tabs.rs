//! The Main window's titlebar band with the tab row and the current Session's actions, and a
//! Session window's thin title bar.

use rune::{Cx, El, PointerPress, PopupItem, PopupMenu, Tx, el, row, text};
use rune_kit::shell::{TabItem, TabOrientation, TabOverflow, TabStrip, TearOutSpec};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};
use rune_theme_opencode::icons;

use crate::app::{Bezel, Dot, Screen, Session, SessionId};
use crate::sidebar;
use crate::view::status_line;
use crate::windows::TITLE_BAR;

pub const TITLEBAR: f32 = 40.0;
const TAB_MIN: f32 = 108.0;
const TAB_GAP: f32 = 4.0;
const ADD_WIDTH: f32 = 28.0;

fn dot_color(k: &Kit, session: &Session) -> rune::Color {
    match (session.dot(), &session.screen) {
        (Some(Dot::Connected), _) => k.c.success.icon,
        (Some(Dot::Connecting), _) => k.c.warning.icon,
        (None, Screen::Ended(_)) => k.c.danger.icon,
        (None, _) => k.c.icon_faint,
    }
}

/// A Tab's status dot, in the place the strip gives an avatar.
pub fn dot(k: &Kit, session: &Session) -> El {
    row()
        .size(16.0, 16.0)
        .center()
        .child(el().size(8.0, 8.0).radius(4.0).fill(dot_color(k, session)))
        .a11y_hidden()
}

fn icon_button(glyph: &'static rune::Icon, label: &str) -> IconButton {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Regular)
        .label(label.to_owned())
}

pub fn titlebar(s: &Bezel, k: &Kit, cx: &mut Cx<Bezel>, layer: &mut Vec<El>) -> El {
    let full = cx.is_full_screen();
    let pinned = s.pinned() && !full;
    let toggle = icon_button(
        if pinned {
            &icons::LAYOUT_LEFT_FULL
        } else {
            &icons::LAYOUT_LEFT
        },
        "",
    )
    .label(match (full, pinned) {
        (true, _) => "Show connections",
        (false, true) => "Auto-hide sidebar",
        (false, false) => "Pin sidebar",
    })
    .shortcut("⌃⌘S")
    .on_press(Bezel::toggle_sidebar)
    .build(k)
    .key("sidebar-toggle")
    .preserve_focus_on_press(true);
    let mut bar = row()
        .key("titlebar")
        .w_full()
        .h(TITLEBAR)
        .pl(cx.titlebar_inset() + 8.0)
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .window_drag();
    let rail = if pinned {
        sidebar::WIDTH - cx.titlebar_inset() - 14.0
    } else {
        28.0
    };
    bar = bar.child(row().w(rail.max(28.0)).center_y().child(el().grow(1.0)).child(toggle));
    let active = s.current().map(|id| id.to_string());
    let items: Vec<TabItem<'_, Bezel>> = s
        .tabs()
        .map(|session| {
            let id = session.id;
            let state = match &session.screen {
                Screen::Live(live) if live.certificate.is_some() => "Verify certificate",
                Screen::Live(live) => match live.state {
                    crate::app::Phase::Connected { .. } => "Connected",
                    crate::app::Phase::Connecting => "Connecting",
                    crate::app::Phase::Reconnecting => "Reconnecting",
                },
                Screen::Unlocking(_) => "Connecting",
                Screen::SignIn(_) => "Sign in",
                Screen::Retry(_) => "Password required",
                Screen::Ended(_) => "Disconnected",
            };
            let address = crate::manage::address_text(&session.to.address);
            let name = if session.to.name == address {
                format!("{address} · {state}")
            } else {
                format!("{} · {address} · {state}", session.to.name)
            };
            TabItem::new(id.to_string(), session.to.name.as_str())
                .avatar(dot(k, session))
                .decorate(move |tab, _| {
                    tab.help(name.clone()).description(name).on_secondary_press(
                        move |_: &mut Bezel, press: PointerPress, tx: &mut Tx| tab_menu(id, press, tx),
                    )
                })
        })
        .collect();
    let plus = IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .label("Connect")
        .shortcut("⌘K")
        .on_press_tx(|s: &mut Bezel, tx: &mut Tx| s.open_palette(tx))
        .build(k)
        .key("new-tab");
    let width = cx.layout_size("tab-row").map(|size| size[0]);
    let overflow = width.is_some_and(|w| w < items.len() as f32 * (TAB_MIN + TAB_GAP) + ADD_WIDTH);
    let strip = TabStrip::new("tabs", TabOrientation::Horizontal)
        .label("Sessions")
        .tabs(items)
        .active(active.as_deref())
        .viewport_width(width.map(|w| if overflow { w - 24.0 } else { w }))
        .overflow(TabOverflow::ShrinkThenScroll {
            min_width: TAB_MIN,
            max_width: 208.0,
            pinned_width: 36.0,
            fade_width: 14.0,
        })
        .gap(TAB_GAP)
        .close_tab_stop(true)
        .drag_state(&s.tabs_drag, |s: &mut Bezel| &mut s.tabs_drag)
        .tear_out(Some(TearOutSpec {
            lone: true,
            ..TearOutSpec::default()
        }))
        .close_icon(&icons::XMARK_SMALL)
        .trailing_action(plus)
        .trailing_width(ADD_WIDTH)
        .on_select(|s: &mut Bezel, id: &str, _: &mut Tx| {
            if let Ok(id) = id.parse() {
                s.reveal(id);
            }
        })
        .on_close(|s: &mut Bezel, id: &str, _: &mut Tx| {
            if let Ok(id) = id.parse() {
                s.close(id);
            }
        })
        .on_reorder(|s: &mut Bezel, r, _: &mut Tx| s.reorder_tab(r.from, r.to))
        .on_tear_out(|s: &mut Bezel, t, tx: &mut Tx| {
            let Ok(id) = t.id.parse() else { return };
            // The new window's title bar lands under the pointer.
            let scale = f64::from(tx.scale());
            let at = t
                .screen_point
                .map(|(x, y)| (x - (120.0 * scale) as i32, y - (16.0 * scale) as i32));
            s.move_to_window(id, at);
        })
        .build_layered(k, layer);
    let mut tabs = row()
        .key("tab-row")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .center_y()
        .on_layout_tx(|s: &mut Bezel, rect, tx: &mut Tx| {
            s.tab_row = Some(rect);
            if let Some(id) = s.active {
                tx.scroll_into_view_in("tabs-scroll", format!("t-{id}"));
            }
        })
        .child(strip);
    // Selection can change outside the strip, including from a Session window.
    if let Some(id) = s.active {
        tabs = tabs.child(
            el().key(format!("active-tab-{id}"))
                .absolute(0.0, 0.0)
                .a11y_hidden()
                .on_mount(move |_: &mut Bezel, tx: &mut Tx| {
                    tx.scroll_into_view_in("tabs-scroll", format!("t-{id}"));
                }),
        );
    }
    if overflow {
        tabs = tabs.child(
            icon_button(&icons::CHEVRON_DOWN, "Show all tabs")
                .on_press_tx(|s: &mut Bezel, tx: &mut Tx| {
                    let menu = s.tabs().enumerate().fold(PopupMenu::new(), |menu, (index, session)| {
                        menu.item(
                            PopupItem::new(session.id.to_string(), format!("{}. {}", index + 1, session.to.name))
                                .checked(s.current() == Some(session.id)),
                        )
                    });
                    tx.popup_menu(menu, "all-tabs", |s: &mut Bezel, choice, _| {
                        if let Some(id) = choice.and_then(|v| v.parse().ok()) {
                            s.reveal(id);
                        }
                    });
                })
                .build(k)
                .key("all-tabs"),
        );
    }
    bar = bar.child(tabs);
    if let Some(pending) = s.updates.as_ref().and_then(|u| u.pending.as_deref()) {
        bar = bar.child(update_reminder(pending, k));
    }
    if let Some(session) = s.current().and_then(|id| s.session(id)) {
        bar = bar.child(main_actions(session, k));
    }
    bar
}

fn tab_menu(id: SessionId, press: PointerPress, tx: &mut Tx) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("another", "Open another tab"))
        .item(PopupItem::new("window", "Move to new window"))
        .separator()
        .item(PopupItem::new("close", "Close tab"));
    tx.popup_menu(menu, press, move |s: &mut Bezel, picked, _| match picked {
        Some("another") => s.open_another(id),
        Some("window") => s.move_to_window(id, None),
        Some("close") => s.close(id),
        _ => {}
    });
}

/// A scheduled update Sparkle held back (see `updater`), until it is looked at.
fn update_reminder(version: &str, k: &Kit) -> El {
    Button::new(format!("Update to {version}"))
        .icon(&icons::DOWNLOAD)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut Bezel| s.updater.check_now())
        .build(k)
        .key("update-reminder")
        .preserve_focus_on_press(true)
}

/// The current Tab's actions at the right of the tab row.
fn main_actions(session: &Session, k: &Kit) -> El {
    let id = session.id;
    let live = session.live().is_some();
    row()
        .key("tab-actions")
        .gap(2.0)
        .center_y()
        .child(el().w(1.0).h(16.0).mr(4.0).fill(k.c.border_base))
        .child(
            icon_button(&icons::KEYBOARD, "Send Ctrl+Alt+Del")
                .disabled(!live)
                .on_press(move |s: &mut Bezel| s.send_ctrl_alt_del(id))
                .build(k)
                .key("ctrl-alt-del"),
        )
        .child(
            icon_button(&icons::SQUARE_ARROW_TOP_RIGHT, "Move to new window")
                .on_press(move |s: &mut Bezel| s.move_to_window(id, None))
                .build(k)
                .key("move-to-window"),
        )
        .child(
            icon_button(&icons::OUTLINE_MAXIMIZE, "Full screen")
                .shortcut("⌃⌘F")
                .on_press_tx(Bezel::toggle_full_screen)
                .build(k)
                .key("full-screen"),
        )
        .child(more(session, k))
}

/// The … menu: Mute, Disconnect, Save as connection for a New host, and Copy details.
/// IronRDP has no way to sign out of Windows, so there is no Sign out item.
fn more(session: &Session, k: &Kit) -> El {
    let id = session.id;
    let new_host = session.to.connection.is_none();
    let muted = session.muted;
    icon_button(&icons::OUTLINE_DOTS, "More")
        .on_press_tx(move |s: &mut Bezel, tx: &mut Tx| {
            let main = s.here.window == crate::windows::Window::Main;
            let mut menu = PopupMenu::new()
                .item(PopupItem::new("mute", "Mute").checked(muted))
                .item(PopupItem::new(
                    "move",
                    if main {
                        "Move to new window"
                    } else {
                        "Move to main window"
                    },
                ));
            if new_host {
                menu = menu.item(PopupItem::new("save", "Save as connection…"));
            }
            if !main {
                menu = menu.item(PopupItem::new("connections", "Show connections"));
            }
            menu = menu
                .item(PopupItem::new("copy", "Copy details"))
                .separator()
                .item(PopupItem::new("disconnect", "Disconnect"));
            tx.popup_menu(
                menu,
                format!("more-{id}"),
                move |s: &mut Bezel, picked, tx| match picked {
                    Some("mute") => s.toggle_mute(id),
                    Some("move") if main => s.move_to_window(id, None),
                    Some("move") => s.move_to_main(id),
                    Some("connections") => s.toggle_sidebar(),
                    Some("disconnect") => s.close(id),
                    Some("save") => s.save_as_connection(id),
                    Some("copy") => {
                        if let Some(session) = s.session(id) {
                            tx.copy(details(session));
                        }
                    }
                    _ => {}
                },
            );
        })
        .build(k)
        .key(format!("more-{id}"))
}

/// What Copy details copies for a Session: where it goes, as whom, how it stands, and the
/// versions.
pub fn details(session: &Session) -> String {
    let address = &session.to.address;
    let mut lines = vec![
        session.to.name.clone(),
        format!("Host: {}:{}", address.host, address.port),
    ];
    match &session.screen {
        Screen::Live(live) => {
            lines.push(format!("Username: {}", live.username));
            lines.push(match live.state {
                crate::app::Phase::Connected { width, height } => format!("Connected at {width} × {height}"),
                crate::app::Phase::Connecting => "Connecting".into(),
                crate::app::Phase::Reconnecting => "Reconnecting".into(),
            });
        }
        Screen::Ended(ended) => lines.push(ended.details.clone()),
        Screen::SignIn(_) | Screen::Unlocking(_) | Screen::Retry(_) => {}
    }
    lines.push(format!(
        "Bezel {}, IronRDP {}",
        env!("CARGO_PKG_VERSION"),
        bezel_rdp::IRONRDP_REVISION
    ));
    lines.join("\n")
}

/// A Session window's title bar: the Connection's name, the status line on hover, and Send
/// Ctrl+Alt+Del, Move to main window and the … menu. Dragging it moves the window, and onto
/// the Main window's tab row makes it a Tab again.
pub fn session_title_bar(s: &Bezel, session: &Session, k: &Kit, inset: f32) -> El {
    let id = session.id;
    let mut bar = row()
        .key("session-titlebar")
        .w_full()
        .h(TITLE_BAR)
        .pl(inset + 8.0)
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .hover_group()
        .on_drag(move |s: &mut Bezel, d, tx: &mut Tx| s.drag_window(id, d, tx))
        .child(
            el().size(8.0, 8.0)
                .radius(4.0)
                .fill(dot_color(k, session))
                .a11y_hidden(),
        )
        .child(
            text(session.to.name.clone())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .max_w(176.0)
                .help(session.to.name.clone())
                .truncate_middle()
                .min_w(64.0),
        );
    if let Some(live) = session.live() {
        bar = bar.child(
            status_line(s, session, live, k)
                .key("status-line")
                .shrink()
                .min_w(0.0)
                .clip_rounded(0.0)
                .group_opacity(0.0, 1.0),
        );
    }
    bar.child(el().grow(1.0))
        .child(
            icon_button(&icons::KEYBOARD, "Send Ctrl+Alt+Del")
                .disabled(session.live().is_none())
                .on_press(move |s: &mut Bezel| s.send_ctrl_alt_del(id))
                .build(k)
                .key("ctrl-alt-del"),
        )
        .child(
            icon_button(&icons::ARROW_UNDO_DOWN, "Move to main window")
                .on_press(move |s: &mut Bezel| s.move_to_main(id))
                .build(k)
                .key("move-to-main"),
        )
        .child(more(session, k))
}
