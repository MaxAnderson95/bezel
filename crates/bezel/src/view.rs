//! Bezel's windows as drawn. The Main window has a deep titlebar band with the tab row, the
//! sidebar, and the raised panel holding the current Tab's Session or the connect box. A
//! Session window has a thin title bar over its Session. Every colour, type style and radius
//! comes from the kit.

use bezel_core::library::{Credential, CredentialId};
use bezel_core::trust::{Certificate, Fingerprint, Question};
use bezel_rdp::{Ended, Input, MouseButton};
use rune::{
    Cx, El, Phase as DragPhase, PointerButton, PopupMenu, SpringPair, Transition, Tx, col, el, icon, row, text,
};
use rune_kit::{
    Button, ButtonVariant, Checkbox, CheckboxColors, ControlSize, Dialog, Field, Keybind, Kit, Select,
    SelectAppearance, Spinner, TextInput,
};
use rune_theme_opencode::icons;

use crate::app::{Bezel, Library, Live, Phase, Prompt, Retry, Screen, Session, SessionId, SignIn, Trust};
use crate::windows::Window;
use crate::{palette, pointer, sheets, sidebar, tabs};

/// The bezel: the gap between the panel's edge and the remote desktop.
const INSET: f32 = 4.0;

pub fn view(s: &Bezel, cx: &mut Cx<Bezel>) -> El {
    match s.here.window {
        Window::Main => main_window(s, cx),
        Window::Session(id) => session_window(s, id, cx),
    }
}

fn main_window(s: &Bezel, cx: &mut Cx<Bezel>) -> El {
    let k = rune_theme_opencode::kit(s.dark(cx.system_dark()));
    let scale = cx.env().scale;
    let full = cx.is_full_screen();
    let mut layer = Vec::new();
    sidebar::overlay(s, k, cx, &mut layer);
    sheets::sheet(s, k, cx, &mut layer);
    let current = s.current().and_then(|id| s.session(id));
    let mut content = match current {
        Some(session) => stage(s, session, k, scale, &mut layer),
        None if s.settings.open
            && let Some(snapshot) = s.library.ready() =>
        {
            let narrow = cx.layout_with("settings-page", |rect| rect[2] < 540.0).unwrap_or(false);
            sheets::settings(s, snapshot, k, narrow)
        }
        None => empty(s, k),
    };
    if let Some(message) = &s.notice
        && (current.is_some() || s.settings.open)
    {
        content = content.child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .max_w(452.0)
                .padding(16.0)
                .child(notice(k, message, "", dismiss(k, Bezel::dismiss_notice))),
        );
    }
    sheets::confirm(s, k, &mut layer);
    palette::floating(s, k, &mut layer);
    // Last, so the question is the top modal over any palette or sheet.
    quit_dialog(s, k, &mut layer);
    // Keep the desktop's last size while Settings is open. A presence spring on the area
    // would also defer Rune's drawn-layout callback until the fade finishes.
    let area = if s.settings.open {
        content
    } else {
        col()
            .key("area")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .on_drawn_layout_tx(|s: &mut Bezel, rect, tx: &mut Tx| s.layout_area(rect, tx))
            .child(content)
    }
    .transition_motion(rune::Anim::INSTANT, rune::Anim::INSTANT);
    let mut inside = col().w_full().grow(1.0).min_h(0.0);
    if !full && let Some((session, live)) = current.and_then(|c| Some((c, c.live()?))) {
        inside = inside.child(status_line(s, session, live, k).key("status-line").px(8.0).h(24.0));
    }
    let panel = if full {
        inside.child(area)
    } else {
        panel(k, inside.child(area))
    };
    let titlebar = tabs::titlebar(s, k, cx, &mut layer);
    let window = if full {
        let mut window = col().w_full().h_full().fill(k.c.bg_deep).child(panel);
        window = if s.here.reveal {
            window.child(
                col()
                    .key("revealed")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .fill(k.c.bg_deep)
                    .on_hover_change(|s: &mut Bezel, inside, _: &mut Tx| s.here.reveal = inside)
                    .child(titlebar),
            )
        } else {
            window.child(
                el().key("reveal-edge")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h(4.0)
                    .on_hover_change(|s: &mut Bezel, inside, _: &mut Tx| s.here.reveal |= inside),
            )
        };
        window
    } else {
        let mut body = row().w_full().grow(1.0).min_h(0.0);
        if s.pinned() {
            // Pinning and unpinning slide it in and out as the auto-hidden sidebar does, while
            // the panel springs into or out of its room on the same spring.
            body = body.child(
                sidebar::sidebar(s, k, cx).transition(
                    Transition::offset(-sidebar::WIDTH, 0.0)
                        .combined(Transition::opacity())
                        .springs(SpringPair::new(k.motion.disclosure, k.motion.disclosure)),
                ),
            );
        }
        body = body.child(
            col()
                .key("stage")
                .token_motion(k.motion.disclosure)
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .pr(8.0)
                .pb(8.0)
                .pl(if s.pinned() { 0.0 } else { 8.0 })
                .child(panel),
        );
        let window = col().w_full().h_full().fill(k.c.bg_deep).child(titlebar).child(body);
        if s.pinned() {
            window
        } else {
            window.child(sidebar::edge())
        }
    };
    rune_kit::root(
        window
            .key(if full { "full-screen" } else { "window" })
            .on_mount(move |s: &mut Bezel, tx: &mut Tx| {
                if s.list.full_screen != full {
                    s.list.full_screen = full;
                    s.list.dismiss();
                } else {
                    tx.live_only();
                }
            }),
        layer,
    )
}

/// The raised, rounded panel the remote desktop sits in.
fn panel(k: &Kit, inside: El) -> El {
    k.elevate(
        col()
            .key("panel")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(INSET)
            .radius(k.radius.lg)
            .fill(k.c.bg_base),
        &k.elevation.raised,
    )
    .clip_rounded(k.radius.lg)
    .child(inside)
}

fn session_window(s: &Bezel, id: SessionId, cx: &mut Cx<Bezel>) -> El {
    let k = rune_theme_opencode::kit(s.dark(cx.system_dark()));
    let scale = cx.env().scale;
    let mut layer = Vec::new();
    let Some(session) = s.session(id) else {
        return rune_kit::root(col().w_full().h_full().fill(k.c.bg_deep), layer);
    };
    let content = stage(s, session, k, scale, &mut layer);
    palette::floating(s, k, &mut layer);
    let area = col()
        .key("area")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_drawn_layout_tx(|s: &mut Bezel, rect, tx: &mut Tx| s.layout_area(rect, tx))
        .child(content);
    let mut window = col().w_full().h_full().fill(k.c.bg_deep);
    if cx.is_full_screen() {
        window = window.child(area);
    } else {
        window = window
            .child(tabs::session_title_bar(s, session, k, cx.titlebar_inset()))
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .px(6.0)
                    .pb(6.0)
                    .child(panel(k, area)),
            );
    }
    rune_kit::root(window, layer)
}

/// What a Tab or Session window shows of its Session, with its dialogs in `layer`.
fn stage(s: &Bezel, session: &Session, k: &Kit, scale: f32, layer: &mut Vec<El>) -> El {
    let id = session.id;
    let shown = match &session.screen {
        Screen::SignIn(sign_in) => sign_in_card(s, session, sign_in, k),
        Screen::Unlocking(_) => connecting(k, &session.to.name),
        Screen::Retry(retry) => retry_card(s, session, retry, k),
        Screen::Live(live) => {
            if let Some(prompt) = &live.certificate {
                certificate_dialog(id, prompt, k, &s.library, layer);
            }
            desktop(s, session, live, k, scale)
        }
        Screen::Ended(ended) => session_card(k, ended_card(id, ended, k)),
    };
    let mut stage = col().w_full().h_full().child(shown);
    if let Some(message) = &session.notice {
        stage = stage.child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .max_w(452.0)
                .padding(16.0)
                .child(notice(
                    k,
                    message,
                    "",
                    dismiss(k, move |s: &mut Bezel| s.dismiss_session_notice(id)),
                )),
        );
    }
    stage
}

/// The status line: host, username, the live remote size, and "Trusted" when the certificate
/// was verified.
pub fn status_line(s: &Bezel, session: &Session, live: &Live, k: &Kit) -> El {
    let state = match live.state {
        Phase::Connected { width, height } => {
            let retina = s.area_of(s.here.window).is_some_and(|a| a.scale > 1.0);
            format!("{width} × {height}{}", if retina { " Retina" } else { "" })
        }
        Phase::Connecting => "Connecting…".into(),
        Phase::Reconnecting => "Reconnecting…".into(),
    };
    let compact = s.area_of(s.here.window).is_some_and(|a| a.width < 560.0) || s.here.window != Window::Main;
    let mut line = row()
        .gap(8.0)
        .center_y()
        .child(
            text(format!("{}:{}", session.to.address.host, session.to.address.port))
                .font(k.ty.mono)
                .color(k.c.text_base)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(el().w(1.0).h(12.0).fill(k.c.border_base))
        .child(
            text(live.username.clone())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(text(state).font(k.ty.text_xsmall).color(k.c.text_muted));
    if matches!(live.state, Phase::Connected { .. }) && live.trust == Trust::Verified {
        let shield = icon(&icons::SHIELD, 16.0).color(k.c.icon_muted).label("Trusted");
        line = line.child(
            row()
                .gap(4.0)
                .center_y()
                .child(shield)
                .children((!compact).then(|| text("Trusted").font(k.ty.text_xsmall).color(k.c.text_muted))),
        );
    }
    line
}

/// The Main window's panel with no Tab: connect inline or save a Connection.
fn empty(s: &Bezel, k: &Kit) -> El {
    let typing = !s.here.palette.query.text.trim().is_empty();
    let mark = el()
        .size(32.0, 32.0)
        .center()
        .radius(k.radius.lg)
        .fill(rune_theme_opencode::brand(k.dark))
        .child(
            el().size(22.0, 22.0)
                .radius(k.radius.xs)
                .fill(rune_theme_opencode::ember(true, 5)),
        )
        .a11y_hidden();
    let heading = row().w_full().gap(12.0).center_y().child(mark).child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .child(text("Connect to a desktop").font(k.ty.body_medium).color(k.c.text_base))
            .child(
                text("Enter a host name or IP address, then press Return.")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .w_full()
                    .wrap(),
            ),
    );
    let mut column = col()
        .w_full()
        .max_w(460.0)
        .min_h(0.0)
        .shrink()
        .gap(14.0)
        .child(heading)
        .child(palette::inline(s, k));
    if let Library::Failed(error) = &s.library {
        column = column.child(notice(
            k,
            error,
            "Bezel can't show or save connections, credentials or certificates until the file is fixed.",
            Button::new("Open data folder")
                .control_size(ControlSize::Small)
                .on_press(Bezel::open_data_folder)
                .build(k),
        ));
    }
    if !typing && let Some(library) = s.library.ready() {
        let mut actions = row().w_full().center_y().gap(8.0).child(
            Button::new("Add connection")
                .icon(&icons::PLUS)
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Bezel| s.new_connection(None))
                .build(k)
                .key("add-connection"),
        );
        if !library.connections.is_empty() && (!s.pinned() || s.list.full_screen) {
            actions = actions.child(el().grow(1.0)).child(
                Button::new("Connections")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(Bezel::browse_connections)
                    .build(k)
                    .key("browse"),
            );
            // Out of full screen, ⌃⌘S pins the sidebar instead.
            if s.list.full_screen {
                actions = actions.child(Keybind::new(&["⌃", "⌘", "S"]).build(k));
            }
        }
        column = column.child(actions);
    }
    if let Some(error) = &s.notice {
        column = column.child(notice(k, error, "", dismiss(k, Bezel::dismiss_notice)));
    }
    col()
        .w_full()
        .h_full()
        .items_center()
        .padding(20.0)
        .child(el().h_frac(0.24).max_h(200.0).shrink())
        .child(column)
}

fn connecting(k: &Kit, name: &str) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .padding(16.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(Spinner::new().build(k))
                .child(text("Connecting…").font(k.ty.body_medium).color(k.c.text_base)),
        )
        .child(
            text(name.to_owned())
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .truncate()
                .w_full()
                .align(rune::Align::Center),
        )
}

/// ⌘Q with Sessions open.
fn quit_dialog(s: &Bezel, k: &Kit, layer: &mut Vec<El>) {
    if !s.quitting {
        return;
    }
    let open = s.sessions.iter().filter(|x| x.is_open()).count();
    let title = match open {
        1 => "Disconnect 1 Session and quit?".to_owned(),
        n => format!("Disconnect {n} Sessions and quit?"),
    };
    let body = col().w_full().px(16.0).pb(16.0).child(buttons(
        Button::new("Cancel")
            .on_press(Bezel::cancel_quit)
            .build(k)
            .key("quit-cancel"),
        Button::new("Disconnect and quit")
            .variant(ButtonVariant::Contrast)
            .on_press_tx(|s: &mut Bezel, tx: &mut Tx| s.quit(tx))
            .build(k)
            .key("quit-confirm")
            .default_button(),
    ));
    Dialog::new("quit", title)
        .description("Windows keeps each user signed in on the server.")
        .open(true)
        .fit()
        .width(400.0)
        .on_close(Bezel::cancel_quit)
        .child(body)
        .build(k, layer);
}

/// Session-local forms leave the tab strip and Connections available. Only a trust decision
/// takes over the whole window.
fn session_card(k: &Kit, content: El) -> El {
    col().w_full().h_full().padding(14.0).center().child(
        col()
            .w_full()
            .max_w(420.0)
            .min_h(0.0)
            .shrink()
            .radius(k.radius.lg)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_base)
            .scroll(Default::default())
            .child(content),
    )
}

fn warning_heading(k: &Kit, title: String, detail: String) -> El {
    row()
        .w_full()
        .items_start()
        .gap(10.0)
        .child(icon(&icons::WARNING, 18.0).mt(2.0).color(k.c.warning.icon))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(title)
                        .font(k.ty.body_medium)
                        .color(k.c.text_base)
                        .wrap_anywhere()
                        .w_full(),
                )
                .child(
                    text(detail)
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap_anywhere()
                        .w_full(),
                ),
        )
}

/// The wrong-password prompt in place of the Session: a new password for the Credential, saved
/// for every Connection that uses it.
fn retry_card(s: &Bezel, session: &Session, retry: &Retry, k: &Kit) -> El {
    let id = session.id;
    let credential = &retry.credential;
    let name = &credential.name;
    let users = s.library.ready().map_or(0, |l| l.used_by(&credential.id).len());
    let title = if retry.rejected {
        format!("Sign-in failed for {name}")
    } else {
        format!("No password saved for {name}")
    };
    let host = &session.to.address.host;
    let detail = match users {
        0 | 1 => format!("Save the password in Keychain and try {host} again."),
        n => format!("Saving updates all {n} connections that use this credential and retries {host}."),
    };
    let label = format!("Password for {}", credential.username);
    let password = TextInput::new(&retry.password)
        .label(label.clone())
        .width(None)
        .secure()
        .invalid(retry.error.is_some())
        .on_edit(move |s: &mut Bezel| {
            s.field(id, |screen| match screen {
                Screen::Retry(retry) => Some(&mut retry.password),
                _ => None,
            })
        })
        .on_submit(move |s: &mut Bezel, _: &mut Tx| s.retry(id))
        .build(k)
        .key("retry-password");
    let mut card = col()
        .key("retry")
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .child(warning_heading(k, title, detail))
        .child(Field::new().label(label).control(password).build(k));
    if let Some(error) = &retry.error {
        card = card.child(text(error.clone()).font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    let saving = retry.saving();
    card = card.child(buttons(
        Button::new("Cancel")
            .on_press(move |s: &mut Bezel| s.cancel_sign_in(id))
            .build(k),
        Button::new(if saving { "Saving…" } else { "Save and retry" })
            .variant(ButtonVariant::Contrast)
            .disabled(saving)
            .on_press(move |s: &mut Bezel| s.retry(id))
            .build(k)
            .key("retry-save")
            .default_button(),
    ));
    session_card(k, card)
}

/// Why the Session ended and how to reconnect.
fn ended_card(id: SessionId, ended: &Ended, k: &Kit) -> El {
    let details = ended.details.clone();
    let actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            Button::new("Copy details")
                .variant(ButtonVariant::Ghost)
                .icon(&icons::COPY)
                .on_press_tx(move |_: &mut Bezel, tx: &mut Tx| tx.copy(details.clone()))
                .build(k),
        )
        .child(el().grow(1.0))
        .child(
            Button::new("Close")
                .on_press(move |s: &mut Bezel| s.close(id))
                .build(k)
                .key("ended-close"),
        )
        .child(
            Button::new("Reconnect")
                .variant(ButtonVariant::Contrast)
                .on_press(move |s: &mut Bezel| s.reconnect(id))
                .build(k)
                .key("ended-reconnect")
                .default_button(),
        );
    col()
        .key("ended")
        .w_full()
        .gap(16.0)
        .padding(16.0)
        .child(warning_heading(k, "Session disconnected".into(), ended.message.clone()))
        .child(actions)
}

/// A problem worth reading, with its one action.
fn notice(k: &Kit, message: &str, detail: &str, action: El) -> El {
    let mut card = col()
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(k.radius.md)
        .fill(k.c.warning.bg)
        .border(1.0, k.c.warning.border)
        .child(
            text(message.to_owned())
                .font(k.ty.ui)
                .color(k.c.warning.fg)
                .wrap()
                .w_full(),
        );
    if !detail.is_empty() {
        card = card.child(
            text(detail.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    // In a row, so the button keeps its own width.
    card.child(row().w_full().child(action))
}

fn dismiss(k: &Kit, act: impl Fn(&mut Bezel) + Clone + 'static) -> El {
    Button::new("Dismiss")
        .control_size(ControlSize::Small)
        .on_press(act)
        .build(k)
}

fn sign_in_card(s: &Bezel, session: &Session, sign_in: &SignIn, k: &Kit) -> El {
    let id = session.id;
    let waiting = sign_in.waiting();
    let credentials = s.library.ready().map(|l| l.credentials.as_slice()).unwrap_or_default();
    let mut body = col()
        .key(format!("sign-in-{id}"))
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .on_key_preview(move |s: &mut Bezel, e, _| {
            if e.key != rune::Key::Escape {
                return false;
            }
            s.cancel_sign_in(id);
            true
        })
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .pb(2.0)
                .child(icon(&icons::LOCK, 16.0).color(k.c.icon_muted))
                .child(text("Sign in").font(k.ty.body_medium).color(k.c.text_base))
                .child(
                    text(crate::manage::address_text(&session.to.address))
                        .font(k.ty.mono)
                        .color(k.c.text_muted)
                        .grow(1.0)
                        .shrink()
                        .wrap_anywhere(),
                ),
        );
    if !credentials.is_empty() {
        let current = sign_in
            .credential
            .as_ref()
            .and_then(|c| credentials.iter().find(|x| &x.id == c))
            .map_or(TYPE_IT.to_owned(), |c| c.name.clone());
        let choices = std::iter::once((None, TYPE_IT.to_owned()))
            .chain(credentials.iter().map(|c| (Some(c.id.clone()), c.name.clone())))
            .collect();
        body = body.child(sign_in_row(
            k,
            "Credential",
            picker(
                k,
                "sign-in-credential",
                "Credential",
                &current,
                choices,
                &sign_in.credential,
                move |s: &mut Bezel, picked| s.sign_in_with(id, picked),
            ),
        ));
    }
    if sign_in.credential.is_none() {
        body = body.child(sign_in_fields(id, sign_in, k));
    }
    if let Some(error) = &sign_in.error {
        body = body.child(text(error.clone()).font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    body = body.child(buttons(
        Button::new("Cancel")
            .on_press(move |s: &mut Bezel| s.cancel_sign_in(id))
            .build(k),
        Button::new(if waiting { "Connecting…" } else { "Connect" })
            .variant(ButtonVariant::Contrast)
            .disabled(waiting)
            .on_press(move |s: &mut Bezel| s.sign_in(id))
            .build(k)
            .key("sign-in-connect")
            .default_button(),
    ));
    session_card(k, body)
}

/// The sign-in picker's choice for typing a username and password.
const TYPE_IT: &str = "Enter manually";

/// Every checkbox in Bezel. The kit draws an empty box with its weakest edge and a checked one
/// in a faint fill, which both vanish on Bezel's panels. Here the empty box's edge is the muted
/// icon colour, at least 3:1 against the panel in light and dark (WCAG 1.4.11), and a checked
/// box is solid with an inverse mark.
fn checkbox(k: &Kit, checkbox: Checkbox) -> El {
    let mut kit = k.clone();
    kit.c.border_weak = k.c.icon_muted;
    kit.c.border_hover = k.c.icon_muted;
    kit.metrics.checkbox = Some(CheckboxColors {
        fill: k.c.icon_base,
        border: k.c.icon_base,
        mark: k.c.icon_inverse,
    });
    checkbox.build(&kit)
}

fn sign_in_row(k: &Kit, label: &str, control: El) -> El {
    row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(text(label.to_owned()).w(78.0).font(k.ty.ui_medium).color(k.c.text_base))
        .child(col().grow(1.0).min_w(0.0).child(control))
}

fn sign_in_fields(id: SessionId, sign_in: &SignIn, k: &Kit) -> El {
    type Pick = fn(&mut Screen) -> Option<&mut rune::TextEdit>;
    let input = move |edit: &rune::TextEdit, label: &'static str, pick: Pick| {
        TextInput::new(edit)
            .label(label)
            .width(None)
            .on_edit(move |s: &mut Bezel| s.field(id, pick))
            .on_submit(move |s: &mut Bezel, _: &mut Tx| s.sign_in(id))
    };
    let username = sign_in_row(
        k,
        "Username",
        input(&sign_in.username, "Username", |screen| match screen {
            Screen::SignIn(sign_in) => Some(&mut sign_in.username),
            _ => None,
        })
        .placeholder(r"DOMAIN\user or user@domain")
        .build(k)
        .key("sign-in-username"),
    );
    let password = sign_in_row(
        k,
        "Password",
        input(&sign_in.password, "Password", |screen| match screen {
            Screen::SignIn(sign_in) => Some(&mut sign_in.password),
            _ => None,
        })
        .secure()
        .invalid(sign_in.error.is_some())
        .build(k)
        .key("sign-in-password"),
    );
    let mut fields = col().w_full().gap(10.0).child(username).child(password).child(
        row().w_full().pl(88.0).child(
            checkbox(
                k,
                Checkbox::new(sign_in.save)
                    .label("Save as credential")
                    .on_toggle(move |s: &mut Bezel| s.toggle_save_credential(id)),
            )
            .key("sign-in-save"),
        ),
    );
    if sign_in.save {
        fields = fields.child(sign_in_row(
            k,
            "Save as",
            input(&sign_in.save_name, "Credential name", |screen| match screen {
                Screen::SignIn(sign_in) => Some(&mut sign_in.save_name),
                _ => None,
            })
            .placeholder("Domain admin")
            .build(k)
            .key("sign-in-save-name"),
        ));
    }
    fields
}

/// A field showing the chosen Credential that opens a native menu of the saved ones, with
/// `none` (Ask each time, or typing one) first.
pub fn credential_picker(
    k: &Kit,
    key: &'static str,
    credentials: &[Credential],
    current: Option<&CredentialId>,
    none: &'static str,
    label: &str,
    pick: fn(&mut Bezel, Option<CredentialId>),
) -> El {
    let choices = std::iter::once((None, none.to_owned()))
        .chain(credentials.iter().map(|c| (Some(c.id.clone()), c.name.clone())))
        .collect();
    picker(k, key, "Credential", label, choices, &current.cloned(), pick)
}

/// The kit's select field as the face of a native pop-up menu of `(value, title)` choices.
/// `name` says what the choice is for; `label` shows the current one.
pub fn picker<T: Clone + PartialEq + 'static>(
    k: &Kit,
    key: &'static str,
    name: &str,
    label: &str,
    choices: Vec<(T, String)>,
    current: &T,
    pick: impl Fn(&mut Bezel, T) + Clone + 'static,
) -> El {
    let menu = picker_menu(&choices, current);
    Select::new(key, &[label])
        .label(name)
        .current(Some(label))
        .appearance(SelectAppearance::Field)
        .fill()
        .on_toggle_tx(move |_: &mut Bezel, tx: &mut Tx| {
            let (choices, pick) = (choices.clone(), pick.clone());
            tx.popup_menu(
                menu.clone(),
                format!("{key}-trigger"),
                move |s: &mut Bezel, picked, _| {
                    let choice = picked.and_then(|id| choices.get(id.parse::<usize>().ok()?));
                    if let Some((value, _)) = choice {
                        pick(s, value.clone());
                    }
                },
            );
        })
        .build(k, &mut Vec::new())
}

/// Items are named by their place in `choices`: Rune refuses a menu with an empty or repeated
/// item ID, and the values themselves may be empty (Ask each time, no Group).
fn picker_menu<T: PartialEq>(choices: &[(T, String)], current: &T) -> PopupMenu {
    let selected = choices.iter().position(|(value, _)| value == current).unwrap_or(0);
    let items = choices
        .iter()
        .enumerate()
        .map(|(i, (_, title))| (i.to_string(), title.clone()));
    PopupMenu::picker(items, &selected.to_string())
}

pub fn buttons(secondary: El, primary: El) -> El {
    row()
        .w_full()
        .gap(8.0)
        .pt(4.0)
        .child(el().grow(1.0))
        .child(secondary)
        .child(primary)
}

fn certificate_dialog(id: SessionId, prompt: &Prompt, k: &Kit, library: &Library, layer: &mut Vec<El>) {
    let host = &prompt.request.host;
    // Without its saved certificates Bezel can't tell a new certificate from a changed one,
    // and can't save one either.
    let unreadable = matches!(library, Library::Failed(_));
    let trust = move |s: &mut Bezel| s.trust(id);
    let refuse = move |s: &mut Bezel| s.refuse_certificate(id);
    let dialog = match &prompt.request.question {
        Question::FirstUse(certificate) => {
            let mut remember = Checkbox::new(prompt.remember)
                .label("Remember this certificate")
                .disabled(unreadable)
                .on_toggle(move |s: &mut Bezel| s.toggle_remember(id));
            // An empty description still takes a line, which pushes the label above the box.
            if unreadable {
                remember = remember.description(
                    "Bezel can't read its saved certificates, so it can't tell whether this one changed or remember it",
                );
            }
            let body = col()
                .w_full()
                .gap(12.0)
                .min_h(0.0)
                .shrink()
                .scroll(Default::default())
                .px(16.0)
                .pb(16.0)
                .child(facts(k, certificate))
                .child(checkbox(k, remember).key("certificate-remember"))
                .child(buttons(
                    Button::new("Cancel").on_press(refuse).build(k),
                    Button::new("Trust and connect")
                        .variant(ButtonVariant::Contrast)
                        .on_press(trust)
                        .build(k)
                        .key("certificate-trust")
                        .default_button(),
                ));
            Dialog::new("certificate", format!("Bezel can't verify {host}"))
                .description("Check the SHA-256 fingerprint with the server administrator before connecting.")
                .child(body)
        }
        Question::Changed { presented, .. } if prompt.confirming => {
            let body = col().w_full().gap(16.0).px(16.0).pb(16.0).child(buttons(
                Button::new("Cancel")
                    .on_press(move |s: &mut Bezel| s.confirm_change(id, false))
                    .build(k)
                    .default_button(),
                Button::new("Trust new certificate")
                    .variant(ButtonVariant::Danger)
                    .on_press(trust)
                    .build(k),
            ));
            Dialog::new("certificate", format!("Trust the new certificate for {host}?"))
                .description(format!(
                    "Bezel will forget the certificate it trusted and remember the one with fingerprint {}.",
                    grouped(presented.sha256)
                ))
                .child(body)
        }
        Question::Changed { trusted, presented } => {
            let old = grouped(trusted.sha256);
            let changed = col()
                .w_full()
                .gap(8.0)
                .child(fact(k, "Trusted", date(trusted.remembered)))
                .child(fact_el(
                    k,
                    "Old SHA-256",
                    fingerprint_text(k, &old).strike(0, old.len(), None),
                ))
                .child(fact_el(
                    k,
                    "New SHA-256",
                    fingerprint_text(k, &grouped(presented.sha256)),
                ))
                .child(fact(k, "Issued by", issuer(presented)))
                .child(fact(k, "Issued", date(presented.not_before)));
            let body = col()
                .w_full()
                .gap(12.0)
                .min_h(0.0)
                .shrink()
                .scroll(Default::default())
                .px(16.0)
                .pb(16.0)
                .child(
                    col()
                        .w_full()
                        .padding(10.0)
                        .radius(k.radius.md)
                        .fill(k.c.danger.bg)
                        .border(1.0, k.c.danger.border)
                        .child(changed),
                )
                .child(buttons(
                    Button::new("Trust new certificate…")
                        .variant(ButtonVariant::Danger)
                        .on_press(move |s: &mut Bezel| s.confirm_change(id, true))
                        .build(k),
                    Button::new("Don't connect")
                        .variant(ButtonVariant::Contrast)
                        .on_press(refuse)
                        .build(k)
                        .default_button(),
                ));
            Dialog::new("certificate", format!("{host} has a different certificate"))
                .description("Someone may be intercepting the connection, or the server's certificate was replaced.")
                .child(body)
        }
    };
    dialog.open(true).fit().width(512.0).on_close(refuse).build(k, layer);
}

fn facts(k: &Kit, certificate: &Certificate) -> El {
    col()
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .fill(k.c.bg_base)
        .radius(k.radius.md)
        .child(fact(k, "Issued to", certificate.subject.clone()))
        .child(fact(k, "Issued by", issuer(certificate)))
        .child(fact(k, "Expires", date(certificate.not_after)))
        .child(fact_el(k, "SHA-256", fingerprint_text(k, &grouped(certificate.sha256))))
}

pub fn fact(k: &Kit, label: &str, value: String) -> El {
    fact_el(k, label, text(value).font(k.ty.ui).color(k.c.text_base).wrap_anywhere())
}

pub fn fact_el(k: &Kit, label: &str, value: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(text(label.to_owned()).font(k.ty.ui).color(k.c.text_muted).w(96.0))
        .child(value.grow(1.0).shrink().min_w(0.0))
}

pub fn fingerprint_text(k: &Kit, fingerprint: &str) -> El {
    text(fingerprint.to_owned())
        .font(k.ty.mono)
        .color(k.c.text_base)
        .wrap()
        .selectable(true)
}

fn issuer(certificate: &Certificate) -> String {
    if certificate.self_signed {
        format!("{} (self-signed)", certificate.issuer)
    } else {
        certificate.issuer.clone()
    }
}

pub fn date(date: time::Date) -> String {
    format!("{} {}, {}", date.month(), date.day(), date.year())
}

/// Groups of four hex digits, as fingerprints are read aloud and compared.
pub fn grouped(fingerprint: Fingerprint) -> String {
    let hex = fingerprint.to_string();
    hex.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The element key of the Session's remote desktop. Each Session has its own, so switching
/// Tabs mounts the new one, which takes the keyboard.
pub fn desktop_key(id: SessionId) -> String {
    format!("desktop-{id}")
}

fn desktop(s: &Bezel, session: &Session, live: &Live, k: &Kit, scale: f32) -> El {
    let Some(area) = s.area_of(s.here.window) else {
        return el();
    };
    let id = session.id;
    let frame = match live.state {
        Phase::Connected { width, height } => Some((width, height)),
        Phase::Connecting | Phase::Reconnecting => {
            let (width, height) = live.handle.framebuffer().size();
            (width > 0).then_some((width as u16, height as u16))
        }
    };
    let Some(frame) = frame else {
        return connecting(k, &session.to.name);
    };
    let [width, height] = desktop_size([area.width, area.height], frame, scale);
    let key = desktop_key(id);
    let focus = key.clone();
    let refocus = key.clone();
    let mut desktop = el()
        .key(key)
        .label("Remote desktop")
        .size(width, height)
        .pixels(live.handle.framebuffer())
        .focusable(true)
        .cursor(pointer::cursor(&live.pointer, scale))
        .pointer_buttons([
            PointerButton::Secondary,
            PointerButton::Middle,
            PointerButton::Back,
            PointerButton::Forward,
        ])
        .on_mount(move |_: &mut Bezel, tx: &mut Tx| tx.focus(focus.clone(), false))
        .on_pointer_move_local(move |s: &mut Bezel, p, tx: &mut Tx| {
            s.input(
                id,
                Input::PointerMove {
                    x: p.x / width,
                    y: p.y / height,
                },
            );
            tx.live_only();
        })
        .on_drag(move |s: &mut Bezel, d, tx: &mut Tx| {
            let button = match tx.button() {
                PointerButton::Primary => MouseButton::Left,
                PointerButton::Secondary => MouseButton::Right,
                PointerButton::Middle => MouseButton::Middle,
                PointerButton::Back => MouseButton::Back,
                PointerButton::Forward => MouseButton::Forward,
                _ => return,
            };
            s.input(
                id,
                Input::PointerMove {
                    x: d.x / width,
                    y: d.y / height,
                },
            );
            match d.phase {
                DragPhase::Down => {
                    tx.focus(refocus.clone(), false);
                    s.input(id, Input::Button { button, pressed: true });
                }
                DragPhase::Up => s.input(id, Input::Button { button, pressed: false }),
                DragPhase::Move => tx.live_only(),
            }
        })
        .on_wheel(move |s: &mut Bezel, e, tx: &mut Tx| {
            s.input(id, Input::Wheel { dx: e.dx, dy: e.dy });
            tx.live_only();
            true
        })
        .on_physical_input(move |s: &mut Bezel, e, tx: &mut Tx| s.physical(id, e, tx));
    if live.state == Phase::Reconnecting {
        desktop = desktop.opacity(0.4);
    }
    let mut stage = col().w_full().h_full().child(desktop);
    if live.state == Phase::Reconnecting {
        stage = stage.child(
            col().absolute(0.0, 0.0).w_full().h_full().center().child(
                k.elevate(
                    row()
                        .center_y()
                        .gap(8.0)
                        .px(14.0)
                        .py(10.0)
                        .radius(k.radius.lg)
                        .fill(k.c.layer_01)
                        .child(Spinner::new().build(k))
                        .child(text("Reconnecting…").font(k.ty.ui_medium).color(k.c.text_base)),
                    &k.elevation.overlay,
                ),
            ),
        );
    }
    stage
}

/// The desktop draws one remote pixel per screen pixel when the frame matches the area (to
/// within the even-width rounding), and stretches to fit while a resize is on its way.
fn desktop_size(area: [f32; 2], frame: (u16, u16), scale: f32) -> [f32; 2] {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let frame = [f32::from(frame.0) / scale, f32::from(frame.1) / scale];
    let close = |a: f32, f: f32| (a - f).abs() <= 2.0 / scale;
    if close(area[0], frame[0]) && close(area[1], frame[1]) {
        frame
    } else {
        area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matching_frame_draws_one_to_one() {
        assert_eq!(desktop_size([1023.5, 700.0], (2046, 1400), 2.0), [1023.0, 700.0]);
    }

    #[test]
    fn a_frame_of_another_size_stretches_to_the_area() {
        assert_eq!(desktop_size([1200.0, 700.0], (2046, 1400), 2.0), [1200.0, 700.0]);
    }

    #[test]
    fn fingerprints_group_by_four() {
        let grouped = grouped(
            "7F3A91C20D5E88B41A6CE34792FD057BC8219E44A06DF1385B72CE0913B68AE5"
                .parse()
                .unwrap(),
        );
        assert!(grouped.starts_with("7F3A 91C2 0D5E"));
        assert_eq!(grouped.split(' ').count(), 16);
    }
}
