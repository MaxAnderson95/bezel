//! Library views in the Main window: the Settings page, management sheets and confirmations.

use bezel_core::keys::CommandKey;
use bezel_core::library::{Appearance, Credential, Setting, SidebarMode, Snapshot};
use bezel_core::trust::TrustedCertificate;
use rune::{Cx, El, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, Field, IconButton, IconButtonVariant, Kit, SegmentedControl, Switch,
    TextInput,
};
use rune_theme_opencode::icons;

use crate::app::{Bezel, today};
use crate::manage::{Certificates, ConnectionForm, Credentials, Delete, GroupForm, Selected, Sheet, default_name};
use crate::view::{buttons, credential_picker, date, fact, fact_el, fingerprint_text, grouped, picker};

pub fn sheet(s: &Bezel, k: &Kit, cx: &Cx<Bezel>, layer: &mut Vec<El>) {
    let Some(snapshot) = s.library.ready() else { return };
    match &s.sheet {
        None => {}
        Some(Sheet::Connection(form)) => connection(form, snapshot, k, layer),
        Some(Sheet::Group(form)) => group(form, k, layer),
        Some(Sheet::Credentials(sheet)) => credentials(sheet, snapshot, k, layer),
        Some(Sheet::Certificates(sheet)) => {
            // The dialog is 80% of the window's height whatever the list holds, so it keeps
            // its size as the search narrows the list.
            let window = cx.layout_with(if cx.is_full_screen() { "full-screen" } else { "window" }, |r| r[3]);
            let header = cx.layout_with("certificates-dialog/header", |r| r[3]);
            let body = window
                .zip(header)
                .map(|(window, header)| (window * 0.8 - header).max(160.0));
            certificates(sheet, snapshot, k, body, layer)
        }
    }
}

fn field(k: &Kit, label: &str, control: El) -> El {
    Field::new().label(label).control(control).build(k)
}

fn error(k: &Kit, message: &str) -> El {
    text(message.to_owned())
        .font(k.ty.ui)
        .color(k.c.danger.fg)
        .wrap_anywhere()
        .w_full()
}

fn connection(form: &ConnectionForm, snapshot: &Snapshot, k: &Kit, layer: &mut Vec<El>) {
    fn edit(s: &mut Bezel, field: fn(&mut ConnectionForm) -> &mut TextEdit) -> &mut TextEdit {
        match &mut s.sheet {
            Some(Sheet::Connection(form)) => field(form),
            _ => &mut s.scratch,
        }
    }
    let default = match bezel_core::address::Address::parse(&form.host.text) {
        Ok(address) => default_name(&address.host),
        Err(_) => "dc01".into(),
    };
    let name = TextInput::new(&form.name)
        .label("Name")
        .placeholder(default)
        .width(None)
        .on_edit(|s: &mut Bezel| edit(s, |form| &mut form.name))
        .on_submit(|s: &mut Bezel, _: &mut Tx| s.save_connection())
        .build(k)
        .key("connection-name");
    let host = TextInput::new(&form.host)
        .label("Host")
        .placeholder("dc01.corp.lan or 10.0.0.5:3390")
        .width(None)
        .invalid(form.error.is_some())
        .on_edit(|s: &mut Bezel| edit(s, |form| &mut form.host))
        .on_change(|s: &mut Bezel, _: &mut Tx| {
            if let Some(Sheet::Connection(form)) = &mut s.sheet {
                form.error = None;
            }
        })
        .on_submit(|s: &mut Bezel, _: &mut Tx| s.save_connection())
        .build(k)
        .key("connection-host");
    const ASK: &str = "Ask each time";
    let credential = form
        .credential
        .as_ref()
        .and_then(|id| snapshot.credential(id))
        .map_or(ASK.to_owned(), |c| c.name.clone());
    let credential = credential_picker(
        k,
        "connection-credential",
        &snapshot.credentials,
        form.credential.as_ref(),
        ASK,
        &credential,
        Bezel::set_form_credential,
    );
    let group_name = form
        .group
        .as_ref()
        .and_then(|id| snapshot.group(id))
        .map_or("Ungrouped".to_owned(), |g| g.name.clone());
    let groups = std::iter::once((None, "Ungrouped".to_owned()))
        .chain(snapshot.groups.iter().map(|g| (Some(g.id.clone()), g.name.clone())))
        .collect();
    let group = picker(
        k,
        "connection-group",
        "Group",
        &group_name,
        groups,
        &form.group,
        Bezel::set_form_group,
    );
    let mut body = col()
        .w_full()
        .gap(12.0)
        .shrink()
        .min_h(0.0)
        .scroll(Default::default())
        .px(16.0)
        .pb(16.0)
        .child(field(k, "Host", host))
        .child(field(k, "Name", name))
        .child(field(k, "Credential", credential))
        .child(field(k, "Group", group));
    if let Some(message) = &form.error {
        body = body.child(error(k, message));
    }
    let saving = form.saving();
    body = body.child(buttons(
        Button::new("Cancel").on_press(Bezel::close_sheet).build(k),
        Button::new(match (saving, form.editing.is_some()) {
            (true, _) => "Saving…",
            (false, true) => "Save",
            (false, false) => "Add connection",
        })
        .variant(ButtonVariant::Contrast)
        .disabled(saving)
        .on_press(Bezel::save_connection)
        .build(k)
        .key("connection-save")
        .default_button(),
    ));
    let title = if form.editing.is_some() {
        "Edit connection"
    } else {
        "New connection"
    };
    Dialog::new("connection", title)
        .open(true)
        .fit()
        .width(440.0)
        .on_close(Bezel::close_sheet)
        .child(body)
        .build(k, layer);
}

fn group(form: &GroupForm, k: &Kit, layer: &mut Vec<El>) {
    let name = TextInput::new(&form.name)
        .label("Name")
        .placeholder("Infrastructure")
        .width(None)
        .on_edit(|s: &mut Bezel| match &mut s.sheet {
            Some(Sheet::Group(form)) => &mut form.name,
            _ => &mut s.scratch,
        })
        .on_submit(|s: &mut Bezel, _: &mut Tx| s.save_group())
        .build(k)
        .key("group-name");
    let body = col()
        .w_full()
        .gap(16.0)
        .px(16.0)
        .pb(16.0)
        .child(field(k, "Name", name))
        .child(buttons(
            Button::new("Cancel").on_press(Bezel::close_sheet).build(k),
            Button::new(if form.renaming.is_some() { "Rename" } else { "Add group" })
                .variant(ButtonVariant::Contrast)
                .disabled(form.name.text.trim().is_empty())
                .on_press(Bezel::save_group)
                .build(k)
                .key("group-save")
                .default_button(),
        ));
    Dialog::new(
        "group",
        if form.renaming.is_some() {
            "Rename group"
        } else {
            "New group"
        },
    )
    .open(true)
    .fit()
    .width(360.0)
    .on_close(Bezel::close_sheet)
    .child(body)
    .build(k, layer);
}

fn credential_usage<'a>(snapshot: &'a Snapshot, query: &str) -> Vec<(&'a Credential, usize)> {
    let mut rows: Vec<_> = snapshot
        .credentials
        .iter()
        .filter(|credential| {
            query.is_empty()
                || credential.name.to_lowercase().contains(query)
                || credential.username.to_lowercase().contains(query)
        })
        .map(|credential| (credential, 0))
        .collect();

    // Only the selected Credential needs the sorted Connections from used_by.
    match rows.as_mut_slice() {
        [] => {}
        [(credential, count)] => {
            *count = snapshot
                .connections
                .iter()
                .filter(|c| c.credential.as_ref() == Some(&credential.id))
                .count();
        }
        _ => {
            let mut counts = std::collections::HashMap::with_capacity(rows.len());
            for id in snapshot.connections.iter().filter_map(|c| c.credential.as_ref()) {
                *counts.entry(id).or_insert(0) += 1;
            }
            for (credential, count) in &mut rows {
                *count = counts.get(&credential.id).copied().unwrap_or_default();
            }
        }
    }
    rows
}

/// The searchable list of Credentials beside the selected one's name, username, password and
/// the Connections using it.
fn credentials(sheet: &Credentials, snapshot: &Snapshot, k: &Kit, layer: &mut Vec<El>) {
    let search = TextInput::new(&sheet.search)
        .label("Search credentials")
        .placeholder("Name or username")
        .leading_icon(k.glyph.search)
        .width(None)
        .on_edit(|s: &mut Bezel| match &mut s.sheet {
            Some(Sheet::Credentials(sheet)) => &mut sheet.search,
            _ => &mut s.scratch,
        })
        .build(k)
        .key("credentials-search");
    let query = sheet.search.text.trim().to_lowercase();
    let mut rows = col().key("credentials-list").role("list").w_full().gap(2.0);
    let usage = credential_usage(snapshot, &query);
    if usage.is_empty() {
        let message = if snapshot.credentials.is_empty() {
            "No credentials yet"
        } else {
            "No matches"
        };
        rows = rows.child(text(message).font(k.ty.ui).color(k.c.text_faint).px(8.0).py(6.0));
    }
    for (credential, count) in usage {
        let selected = matches!(&sheet.selected, Selected::Existing(c) if c.id == credential.id);
        rows = rows.child(credential_row(credential, count, selected, k));
    }
    let add = IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("New credential")
        .on_press(Bezel::new_credential)
        .build(k)
        .key("credentials-new");
    let list = col()
        .w(218.0)
        .h_full()
        .gap(8.0)
        .pr(12.0)
        .child(
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .child(search.grow(1.0).shrink())
                .child(add),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(Default::default())
                .child(rows),
        );
    let detail = match &sheet.selected {
        Selected::Nothing => col()
            .grow(1.0)
            .h_full()
            .center()
            .gap(8.0)
            .child(rune::icon(&icons::LOCK, 20.0).color(k.c.icon_muted))
            .child(text("No credential selected").font(k.ty.ui_medium).color(k.c.text_base))
            .child(
                Button::new("Add credential")
                    .icon(&icons::PLUS)
                    .on_press(Bezel::new_credential)
                    .build(k),
            ),
        Selected::New(_) => credential_detail(sheet, None, snapshot, k),
        Selected::Existing(selected) => match snapshot.credential(&selected.id) {
            Some(credential) => credential_detail(sheet, Some(credential), snapshot, k),
            None => col()
                .grow(1.0)
                .h_full()
                .center()
                .child(text("This credential was deleted").font(k.ty.ui).color(k.c.text_faint)),
        },
    };
    let body = row()
        .w_full()
        .h(400.0)
        .shrink()
        .min_h(0.0)
        .px(16.0)
        .pb(16.0)
        .child(list)
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(detail);
    Dialog::new("credentials", "Credentials")
        .open(true)
        .fit()
        .width(720.0)
        .on_close(Bezel::close_sheet)
        .child(body)
        .build(k, layer);
}

fn credential_row(credential: &Credential, users: usize, selected: bool, k: &Kit) -> El {
    let id = credential.id.clone();
    let mut item = row()
        .key(format!("credential-{}", credential.id))
        .role("listitem")
        .label(credential.name.clone())
        .w_full()
        .h(40.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .hover_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(credential.name.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(credential.username.clone())
                        .font(k.ty.mono)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .child(text(users.to_string()).font(k.ty.small).color(k.c.text_faint))
        .on_press(move |s: &mut Bezel| s.select_credential(&id));
    item = k.interactive(item);
    if selected {
        item = item.fill(k.c.pressed);
    }
    item
}

fn credential_detail(sheet: &Credentials, saved: Option<&Credential>, snapshot: &Snapshot, k: &Kit) -> El {
    let input = |edit: &TextEdit, label: &'static str, field: fn(&mut Credentials) -> &mut TextEdit| {
        TextInput::new(edit)
            .label(label)
            .width(None)
            .on_edit(move |s: &mut Bezel| match &mut s.sheet {
                Some(Sheet::Credentials(sheet)) => field(sheet),
                _ => &mut s.scratch,
            })
            .on_submit(|s: &mut Bezel, _: &mut Tx| s.save_credential())
    };
    let name = input(&sheet.name, "Name", |c| &mut c.name)
        .placeholder("Domain admin")
        .build(k)
        .key("credential-name");
    let username = input(&sheet.username, "Username", |c| &mut c.username)
        .placeholder(r"DOMAIN\user, user@domain or user")
        .build(k)
        .key("credential-username");
    let password = input(&sheet.password, "Password", |c| &mut c.password)
        .placeholder(if saved.is_some() {
            "Leave blank to keep the current password"
        } else {
            ""
        })
        .secure()
        .build(k)
        .key("credential-password");
    let mut password_field = col().w_full().gap(4.0).child(field(k, "Password", password));
    if let Some(updated) = saved.and_then(|c| c.password_updated) {
        password_field = password_field.child(
            text(updated_ago(updated, today()))
                .font(k.ty.caption())
                .color(k.c.text_muted)
                .key("credential-updated"),
        );
    }
    let mut fields = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(2.0)
        .pt(2.0)
        .gap(12.0)
        .scroll(Default::default())
        .child(field(k, "Name", name))
        .child(field(k, "Username", username))
        .child(password_field);
    if let Some(credential) = saved {
        let users = snapshot.used_by(&credential.id);
        let mut used = col().w_full().gap(4.0).child(
            text(match users.len() {
                0 => "Used by no connections".to_owned(),
                1 => "Used by 1 connection".to_owned(),
                n => format!("Used by {n} connections"),
            })
            .font(k.ty.small_medium)
            .color(k.c.text_muted),
        );
        for user in &users {
            used = used.child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(rune::icon(&icons::MONITOR, 14.0).color(k.c.icon_faint))
                    .child(
                        text(user.name.clone())
                            .font(k.ty.ui)
                            .color(k.c.text_base)
                            .shrink()
                            .truncate(),
                    ),
            );
        }
        fields = fields.child(used);
    }
    let mut detail = col()
        .key("credential-detail")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .pl(14.0)
        .gap(8.0)
        .child(fields);
    if let Some(message) = &sheet.error {
        detail = detail.child(error(k, message));
    }
    let saving = sheet.saving();
    let save = Button::new(match (saving, saved.is_some()) {
        (true, _) => "Saving…",
        (false, true) if !sheet.password.text.is_empty() => "Save password",
        (false, true) => "Save",
        (false, false) => "Add credential",
    })
    .variant(ButtonVariant::Contrast)
    .disabled(saving)
    .on_press(Bezel::save_credential)
    .build(k)
    .key("credential-save");
    let mut actions = row().w_full().gap(8.0).center_y();
    if let Some(credential) = saved {
        let id = credential.id.clone();
        actions = actions.child(
            Button::new("Delete…")
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut Bezel| s.ask_delete(Delete::Credential(id.clone())))
                .build(k)
                .key("credential-delete"),
        );
    }
    detail.child(actions.child(el().grow(1.0)).child(save))
}

/// "Password updated today", "… yesterday" or "… n days ago".
pub fn updated_ago(updated: time::Date, today: time::Date) -> String {
    match (today - updated).whole_days() {
        ..=0 => "Password updated today".into(),
        1 => "Password updated yesterday".into(),
        n => format!("Password updated {n} days ago"),
    }
}

/// The Trusted certificates matching the search, one line each, with the fingerprint behind a
/// disclosure. `height` is the body's, once the window and header are laid out.
fn certificates(sheet: &Certificates, snapshot: &Snapshot, k: &Kit, height: Option<f32>, layer: &mut Vec<El>) {
    let all = &snapshot.trusted_certificates;
    let search = TextInput::new(&sheet.search)
        .label("Search certificates")
        .placeholder("Host name")
        .leading_icon(k.glyph.search)
        .width(None)
        .on_edit(|s: &mut Bezel| match &mut s.sheet {
            Some(Sheet::Certificates(sheet)) => &mut sheet.search,
            _ => &mut s.scratch,
        })
        .build(k)
        .key("certificates-search");
    let clear = Button::new("Clear all…")
        .disabled(all.is_empty())
        .on_press(|s: &mut Bezel| s.ask_delete(Delete::Certificates))
        .build(k)
        .key("certificates-clear");
    let query = sheet.search.text.trim().to_lowercase();
    let shown: Vec<_> = all
        .iter()
        .filter(|c| query.is_empty() || format!("{}:{}", c.host, c.port).to_lowercase().contains(&query))
        .collect();
    let mut list = col()
        .key("certificates-list")
        .role("list")
        .w_full()
        .radius(k.radius.lg)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_weak);
    for (index, certificate) in shown.iter().enumerate() {
        if index > 0 {
            list = list.child(el().w_full().h(1.0).fill(k.c.border_weak));
        }
        let expanded = sheet
            .expanded
            .iter()
            .any(|(host, port)| *host == certificate.host && *port == certificate.port);
        list = list.child(certificate_row(certificate, expanded, k));
    }
    let empty = match (all.is_empty(), shown.is_empty()) {
        (true, _) => {
            Some("No trusted certificates yet. Select Remember this certificate when you connect to add one here.")
        }
        (false, true) => Some("No matches"),
        (false, false) => None,
    };
    let content = match empty {
        Some(message) => text(message)
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap()
            .w_full()
            .px(4.0)
            .key("certificates-empty"),
        None => list,
    };
    let mut body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(12.0)
        .px(16.0)
        .pb(16.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(search.grow(1.0).shrink())
                .child(clear),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(Default::default())
                .scroll_edge_fade(12.0)
                .child(content),
        );
    if let Some(height) = height {
        body = body.h(height);
    }
    Dialog::new("certificates", "Trusted certificates")
        .description("Bezel connects to these hosts without asking while they present the same certificate.")
        .open(true)
        .fit()
        .width(560.0)
        .on_close(Bezel::close_sheet)
        .child(body)
        .build(k, layer);
}

fn certificate_row(certificate: &TrustedCertificate, expanded: bool, k: &Kit) -> El {
    let (host, port, sha256) = (certificate.host.clone(), certificate.port, certificate.sha256);
    let toggle = {
        let host = host.clone();
        IconButton::new(if expanded {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Details")
        .expanded(expanded)
        .on_press(move |s: &mut Bezel| s.toggle_certificate(&host, port))
        .build(k)
        .key("details")
    };
    let remove = Button::new("Remove")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press({
            let host = host.clone();
            move |s: &mut Bezel| s.forget_certificate(host.clone(), port, sha256)
        })
        .build(k)
        .key("remove");
    let summary = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(toggle)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(format!("{host}:{port}"))
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "{} · Expires {}",
                        certificate.issuer,
                        date(certificate.not_after)
                    ))
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .truncate(),
                ),
        )
        .child(remove);
    let mut item = col()
        .key(format!("certificate-{host}:{port}"))
        .role("listitem")
        .label(format!("{host}:{port}"))
        .w_full()
        .gap(10.0)
        .px(8.0)
        .py(8.0)
        .child(summary);
    if expanded {
        item = item.child(
            col()
                .w_full()
                .gap(8.0)
                .pl(32.0)
                .pr(8.0)
                .pb(4.0)
                .child(fact_el(k, "SHA-256", fingerprint_text(k, &grouped(sha256))))
                .child(fact(k, "Remembered", date(certificate.remembered))),
        );
    }
    item
}

fn settings_section(k: &Kit, title: &str, rows: impl IntoIterator<Item = El>) -> El {
    let mut group = col()
        .w_full()
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_weak);
    for (index, item) in rows.into_iter().enumerate() {
        if index > 0 {
            group = group.child(
                row()
                    .w_full()
                    .px(16.0)
                    .child(el().w_full().h(1.0).fill(k.c.border_weak)),
            );
        }
        group = group.child(item);
    }
    col()
        .w_full()
        .gap(8.0)
        .role("group")
        .label(title.to_owned())
        .child(
            text(title.to_owned())
                .pl(16.0)
                .font(k.ty.text_xsmall_medium)
                .color(k.c.text_muted),
        )
        .child(group)
}

const APPEARANCES: [(Appearance, &str); 3] = [
    (Appearance::System, "System"),
    (Appearance::Light, "Light"),
    (Appearance::Dark, "Dark"),
];

const COMMAND_KEYS: [(CommandKey, &str); 2] = [
    (CommandKey::MacShortcuts, "Mac shortcuts"),
    (CommandKey::WindowsKey, "Windows key"),
];

/// Settings shares the workspace panel. Back stays reachable while the groups scroll.
pub fn settings(s: &Bezel, snapshot: &Snapshot, k: &Kit, narrow: bool) -> El {
    let shown = s.settings.shown(snapshot.settings);
    let setting = |key: &str, title: &str, description: &str, control: El| {
        let label = col()
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(title.to_owned())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .w_full()
                    .wrap(),
            )
            .child(
                text(description.to_owned())
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .w_full()
                    .wrap(),
            );
        let item = if narrow {
            col().items_start().gap(8.0).child(label.w_full())
        } else {
            row().gap(16.0).center_y().child(label.grow(1.0).shrink())
        };
        item.key(key.to_owned()).w_full().px(16.0).py(12.0).child(control)
    };
    let segmented = |label: &str, labels: &[&str], selected: usize, pick: fn(usize) -> Setting| {
        SegmentedControl::new(labels, Some(selected))
            .label(label.to_owned())
            .fit()
            .on_pick(move |s: &mut Bezel, index, _: &mut Tx| s.set_setting(pick(index)))
            .build(k)
    };
    let appearance = segmented(
        "Appearance",
        &APPEARANCES.map(|(_, label)| label),
        APPEARANCES
            .iter()
            .position(|(a, _)| *a == shown.appearance)
            .unwrap_or(0),
        |index| Setting::Appearance(APPEARANCES[index].0),
    )
    .key("settings-appearance");
    let sidebar = segmented(
        "Sidebar",
        &["Pinned", "Auto hidden"],
        usize::from(shown.sidebar == SidebarMode::AutoHidden),
        |index| Setting::Sidebar([SidebarMode::Pinned, SidebarMode::AutoHidden][index]),
    )
    .key("settings-sidebar");
    let command_key = segmented(
        "Command key",
        &COMMAND_KEYS.map(|(_, label)| label),
        COMMAND_KEYS
            .iter()
            .position(|(c, _)| *c == shown.command_key)
            .unwrap_or(0),
        |index| Setting::CommandKey(COMMAND_KEYS[index].0),
    )
    .key("settings-command-key");
    let remember = shown.remember_certificates;
    let remember = Switch::new(remember)
        .label("Remember certificates by default")
        .hide_label()
        .on_toggle(move |s: &mut Bezel| s.set_setting(Setting::RememberCertificates(!remember)))
        .build(k)
        .key("settings-remember");
    let certificates = Button::new("Manage…")
        .on_press(Bezel::open_certificates)
        .build(k)
        .key("settings-certificates");
    let trusted = match snapshot.trusted_certificates.len() {
        0 => "None remembered yet.".to_owned(),
        1 => "Bezel connects to 1 host without asking.".to_owned(),
        n => format!("Bezel connects to {n} hosts without asking."),
    };
    let folder = Button::new("Open data folder")
        .icon(&icons::FOLDER)
        .on_press(Bezel::open_data_folder)
        .build(k)
        .key("settings-data-folder");
    let workspace = settings_section(
        k,
        "Workspace",
        [
            setting(
                "settings-appearance-row",
                "Appearance",
                "System follows your Mac.",
                appearance,
            ),
            setting(
                "settings-sidebar-row",
                "Sidebar",
                match shown.sidebar {
                    SidebarMode::Pinned => "Keep your connections beside your tabs. ⌃⌘S auto-hides them.",
                    SidebarMode::AutoHidden => {
                        "Point at the window's left edge to show your connections. ⌃⌘S pins them."
                    }
                },
                sidebar,
            ),
        ],
    );
    let sessions = settings_section(
        k,
        "Remote desktop",
        [
            setting(
                "settings-command-key-row",
                "Command key",
                match shown.command_key {
                    CommandKey::MacShortcuts => "⌘C and ⌘V copy and paste. ⌘ alone opens Start.",
                    CommandKey::WindowsKey => "⌘ is the Windows key in every combination.",
                },
                command_key,
            ),
            setting(
                "settings-remember-row",
                "Remember certificates by default",
                "Preselect Remember when you verify a new certificate.",
                remember,
            ),
            setting(
                "settings-certificates-row",
                "Trusted certificates",
                &trusted,
                certificates,
            ),
        ],
    );
    let library = settings_section(
        k,
        "Library",
        [setting(
            "settings-data-folder-row",
            "Data folder",
            "bezel.toml stores your library. Passwords stay in Keychain.",
            folder,
        )],
    );
    let updates = s.updates.as_ref().map(|updates| {
        let check = Button::new("Check Now")
            .disabled(!updates.can_check)
            .on_press(|s: &mut Bezel| s.updater.check_now())
            .build(k)
            .key("settings-check");
        let checks = updates.checks_automatically;
        let auto_check = Switch::new(checks)
            .label("Check automatically")
            .hide_label()
            .on_toggle(move |s: &mut Bezel| s.updater.set_checks_automatically(!checks))
            .build(k)
            .key("settings-auto-check");
        let installs = updates.installs_automatically;
        let auto_install = Switch::new(installs)
            .label("Install automatically")
            .hide_label()
            .disabled(!checks)
            .on_toggle(move |s: &mut Bezel| s.updater.set_installs_automatically(!installs))
            .build(k)
            .key("settings-auto-install");
        let installed = match &updates.pending {
            Some(pending) => format!("Bezel {} is installed. {pending} is ready to install.", updates.version),
            None => format!("Bezel {} is installed.", updates.version),
        };
        settings_section(
            k,
            "Updates",
            [
                setting("settings-check-row", "Version", &installed, check),
                setting(
                    "settings-auto-check-row",
                    "Check automatically",
                    "Look for a new version once a day.",
                    auto_check,
                ),
                setting(
                    "settings-auto-install-row",
                    "Install automatically",
                    "Download updates in the background and install them when Bezel quits.",
                    auto_install,
                ),
            ],
        )
    });
    let back = IconButton::new(&icons::ARROW_LEFT)
        .variant(IconButtonVariant::GhostMuted)
        .label("Back")
        .shortcut("Esc")
        .on_press(Bezel::close_settings)
        .build(k)
        .key("settings-back");
    let header = row()
        .w_full()
        .h(48.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .child(back)
        .child(text("Settings").font(k.ty.body_medium).color(k.c.text_base));
    let mut page = col()
        .key("settings-page")
        .role("region")
        .label("Settings")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(k.c.bg_base)
        .on_mount(|_: &mut Bezel, tx: &mut Tx| tx.focus("settings-back", false))
        .child(header)
        .child(el().w_full().h(1.0).fill(k.c.border_weak));
    if let Some(message) = &s.settings.error {
        page = page.child(col().w_full().px(24.0).pt(12.0).child(error(k, message)));
    }
    let mut groups = col()
        .w_full()
        .max_w(720.0)
        .gap(24.0)
        .py(24.0)
        .child(workspace)
        .child(sessions)
        .child(library);
    if let Some(updates) = updates {
        groups = groups.child(updates);
    }
    page.child(
        col()
            .key("settings-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(Default::default())
            .scroll_edge_fade(12.0)
            .items_center()
            .px(if narrow { 8.0 } else { 16.0 })
            .child(groups),
    )
}

pub fn confirm(s: &Bezel, k: &Kit, layer: &mut Vec<El>) {
    let (Some(delete), Some(snapshot)) = (&s.deleting, s.library.ready()) else {
        return;
    };
    let (title, description, action) = match delete {
        Delete::Connection(id) => {
            let name = snapshot.connection(id).map_or("this connection", |c| c.name.as_str());
            (format!("Delete {name}?"), String::new(), "Delete connection")
        }
        Delete::Group(id) => {
            let name = snapshot.group(id).map_or("this group", |g| g.name.as_str());
            let count = snapshot
                .connections
                .iter()
                .filter(|c| c.group.as_ref() == Some(id))
                .count();
            let description = match count {
                0 => String::new(),
                1 => "Its connection moves to Ungrouped.".into(),
                n => format!("Its {n} connections move to Ungrouped."),
            };
            (format!("Delete {name}?"), description, "Delete group")
        }
        Delete::Credential(id) => {
            let name = snapshot.credential(id).map_or("this credential", |c| c.name.as_str());
            let description = match snapshot.used_by(id).len() {
                0 => "No connections use it. Its password is removed from the Keychain.".into(),
                1 => "1 connection uses it and will ask for a username and password each time. Its password is removed from the Keychain.".into(),
                n => format!(
                    "{n} connections use it and will ask for a username and password each time. Its password is removed from the Keychain."
                ),
            };
            (format!("Delete {name}?"), description, "Delete credential")
        }
        Delete::Certificates => {
            let description = match snapshot.trusted_certificates.len() {
                1 => "Bezel will ask you to verify this host's certificate the next time you connect.".into(),
                n => format!(
                    "Bezel will ask you to verify the certificates of these {n} hosts the next time you connect."
                ),
            };
            ("Clear all trusted certificates?".into(), description, "Clear all")
        }
    };
    let body = col().w_full().px(16.0).pb(16.0).child(buttons(
        Button::new("Cancel")
            .on_press(Bezel::cancel_delete)
            .build(k)
            .key("confirm-cancel")
            .default_button(),
        Button::new(action)
            .variant(ButtonVariant::Danger)
            .on_press(Bezel::delete)
            .build(k)
            .key("confirm-delete"),
    ));
    let mut dialog = Dialog::new("confirm", title)
        .open(true)
        .fit()
        .width(400.0)
        .on_close(Bezel::cancel_delete)
        .child(body);
    if !description.is_empty() {
        dialog = dialog.description(description);
    }
    dialog.build(k, layer);
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    #[test]
    fn counts_connections_for_matching_credentials_in_library_order() {
        use bezel_core::library::Connection;

        let mut snapshot = Snapshot::default();
        for (id, name) in [("b", "Admin"), ("a", "Local"), ("c", "Admin backup")] {
            snapshot.credentials.push(Credential {
                id: id.into(),
                name: name.into(),
                username: format!("User{id}"),
                password_updated: None,
            });
        }
        for (i, id) in [Some("a"), None, Some("b"), Some("unknown"), Some("b")]
            .into_iter()
            .enumerate()
        {
            snapshot.connections.push(Connection {
                id: format!("n_{i}").as_str().into(),
                name: format!("PC {i}"),
                host: format!("pc{i}"),
                port: 3389,
                credential: id.map(Into::into),
                group: None,
            });
        }
        let [b, a, c] = snapshot.credentials.as_slice() else {
            unreachable!()
        };
        assert_eq!(credential_usage(&snapshot, ""), [(b, 2), (a, 1), (c, 0)]);
        assert_eq!(credential_usage(&snapshot, "admin"), [(b, 2), (c, 0)]);
        assert_eq!(credential_usage(&snapshot, "usera"), [(a, 1)]);
        assert!(credential_usage(&snapshot, "missing").is_empty());
    }

    #[test]
    fn says_how_long_ago_the_password_changed() {
        let today = date!(2026 - 11 - 25);
        assert_eq!(updated_ago(today, today), "Password updated today");
        assert_eq!(updated_ago(date!(2026 - 11 - 24), today), "Password updated yesterday");
        assert_eq!(
            updated_ago(date!(2026 - 08 - 23), today),
            "Password updated 94 days ago"
        );
    }
}
