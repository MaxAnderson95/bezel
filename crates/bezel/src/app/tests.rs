use std::sync::Arc;
use std::time::Duration;

use bezel_core::keys::{CommandKey, Keyboard, Scancode};
use bezel_core::library::{Group, GroupId, Library as Store_, Setting, SidebarMode};
use bezel_core::secrets::MemorySecrets;
use rune::{Env, Mods, Runtime};

use super::*;
use crate::manage::{Delete, Selected, Sheet};

/// A Bezel whose Library is a file in a temporary folder, holding the Groups Infrastructure
/// and File servers, the Credential Domain admin (password "old") used by dc01 and dc02, and
/// the ungrouped lab, which asks each time. Hosts point at a local port that takes connections
/// and never answers, so a Session stays connecting until the test says otherwise.
struct Fixture {
    bezel: Bezel,
    secrets: MemorySecrets,
    _alive: (tempfile::TempDir, std::net::TcpListener),
}

fn fixture() -> Fixture {
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bezel.toml");
    let secrets = MemorySecrets::default();
    let mut library = Store_::open(&path, secrets.clone()).unwrap();
    let connection = |id: &str, name: &str, credential: Option<&str>, group: Option<&str>| Connection {
        id: id.into(),
        name: name.into(),
        host: "127.0.0.1".into(),
        port,
        credential: credential.map(Into::into),
        group: group.map(Into::into),
    };
    for change in [
        Change::AddGroup(Group {
            id: "g_infra".into(),
            name: "Infrastructure".into(),
        }),
        Change::AddGroup(Group {
            id: "g_files".into(),
            name: "File servers".into(),
        }),
        Change::AddCredential {
            credential: Credential {
                id: "c_admin".into(),
                name: "Domain admin".into(),
                username: r"CORP\admin.max".into(),
                password_updated: None,
            },
            password: Secret::from("old".to_owned()),
        },
        Change::AddConnection(connection("n_dc01", "dc01", Some("c_admin"), Some("g_infra"))),
        Change::AddConnection(connection("n_dc02", "dc02", Some("c_admin"), Some("g_infra"))),
        Change::AddConnection(connection("n_lab", "lab", None, None)),
    ] {
        library.apply(change).unwrap();
    }
    let mut bezel = Bezel::new();
    let outbox = bezel.outbox.clone();
    bezel.store = Some(Store::open(
        path,
        secrets.clone(),
        move |reply| drop(outbox.send(Message::Store(reply))),
        Arc::new(|| {}),
    ));
    wait_until(&mut bezel, |b| b.library.ready().is_some());
    Fixture {
        bezel,
        secrets,
        _alive: (dir, silent),
    }
}

fn wait_until(bezel: &mut Bezel, done: impl Fn(&Bezel) -> bool) {
    for _ in 0..500 {
        bezel.drain();
        if done(bezel) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn snapshot(bezel: &Bezel) -> &Snapshot {
    bezel.library.ready().unwrap()
}

fn rejected() -> Event {
    Event::SignInFailed {
        wrong_password: true,
        ended: Ended {
            message: "The username or password is incorrect".into(),
            details: String::new(),
            by_user: false,
        },
    }
}

fn connected() -> Event {
    Event::State(State::Connected {
        width: 2048,
        height: 1280,
    })
}

/// The Session's screen.
fn screen(bezel: &Bezel, id: SessionId) -> &Screen {
    &bezel.session(id).expect("the Session").screen
}

fn screen_mut(bezel: &mut Bezel, id: SessionId) -> &mut Screen {
    &mut bezel.session_mut(id).expect("the Session").screen
}

/// The engine behind a live Session.
fn engine(bezel: &Bezel, id: SessionId) -> u64 {
    match screen(bezel, id) {
        Screen::Live(live) => live.engine,
        _ => panic!("not live"),
    }
}

/// A Tab for `connection` signed in as if with `credential`, with engine `engine`.
fn live_tab(bezel: &mut Bezel, connection: &str, credential: Option<&str>, engine: u64) -> SessionId {
    let found = snapshot(bezel).connection(&connection.into()).unwrap().clone();
    let signing = credential.map(|id| Signing {
        credential: snapshot(bezel).credential(&id.into()).unwrap().clone(),
        adding: None,
        assign: false,
    });
    let id = bezel.next_id();
    let mut session = fixture_session(id, Destination::connection(&found), Phase::Connecting, None);
    if let Screen::Live(live) = &mut session.screen {
        live.engine = engine;
        live.signing = signing;
        live.keyboard = Keyboard::default();
    }
    bezel.sessions.push(session);
    bezel.activate(id);
    id
}

#[test]
fn a_rejected_password_is_saved_to_the_credential_and_the_connection_retries() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    let id = live_tab(&mut bezel, "n_dc01", Some("c_admin"), 700);
    bezel.on_engine(700, rejected());
    let Screen::Retry(retry) = screen_mut(&mut bezel, id) else {
        panic!("expected the wrong-password prompt");
    };
    assert!(retry.rejected);
    assert_eq!(retry.credential.id, CredentialId::from("c_admin"));
    retry.password = TextEdit::new("new");
    bezel.retry(id);
    assert!(matches!(screen(&bezel, id), Screen::Retry(r) if r.saving()));
    wait_until(&mut bezel, |b| matches!(screen(b, id), Screen::Live(_)));
    assert_eq!(secrets.get(&"c_admin".into()), Some(Secret::from("new".to_owned())));
    assert_eq!(
        snapshot(&bezel).credential(&"c_admin".into()).unwrap().password_updated,
        Some(today())
    );
    let Screen::Live(live) = screen(&bezel, id) else {
        panic!()
    };
    assert_ne!(live.engine, 700, "the retry is a new engine");
    assert_eq!(
        live.signing.as_ref().map(|s| s.credential.id.clone()),
        Some("c_admin".into())
    );
}

#[test]
fn a_rejected_typed_password_brings_the_sign_in_sheet_back() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let id = live_tab(&mut bezel, "n_dc01", None, 700);
    bezel.on_engine(700, rejected());
    assert!(matches!(screen(&bezel, id), Screen::SignIn(s) if s.error.is_some()));
}

#[test]
fn a_connection_with_a_credential_reads_its_password_and_connects() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    bezel.open(&"n_dc01".into(), Opening::Tab, false);
    assert_eq!(bezel.dot(&"n_dc01".into()), Some(Dot::Connecting));
    let dc01 = bezel.active.unwrap();
    wait_until(&mut bezel, |b| matches!(screen(b, dc01), Screen::Live(_)));
    let lab = ConnectionId::from("n_lab");
    bezel.open(&lab, Opening::Tab, false);
    let tab = bezel.active.unwrap();
    assert_ne!(tab, dc01, "lab opens in a Tab of its own");
    assert!(matches!(screen(&bezel, tab), Screen::SignIn(_)));
    assert!(matches!(screen(&bezel, dc01), Screen::Live(_)), "dc01 keeps running");
}

#[test]
fn opening_an_open_connection_switches_to_it_and_option_opens_another() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = ConnectionId::from("n_dc01");
    bezel.open(&dc01, Opening::Tab, false);
    let first = bezel.active.unwrap();
    bezel.open(&"n_lab".into(), Opening::Tab, false);
    bezel.open(&dc01, Opening::Tab, false);
    assert_eq!(bezel.active, Some(first));
    assert_eq!(bezel.sessions.len(), 2);
    bezel.open(&dc01, Opening::Tab, true);
    assert_eq!(bezel.sessions.len(), 3);
    assert_ne!(bezel.active, Some(first));
}

#[test]
fn a_missing_password_asks_for_one_and_stale_replies_are_ignored() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let to = Destination::connection(snapshot(&bezel).connection(&"n_dc01".into()).unwrap());
    let id = bezel.add(to, Opening::Tab);
    *screen_mut(&mut bezel, id) = Screen::Unlocking(Unlocking {
        credential: "c_admin".into(),
        request: 5,
    });
    bezel.on_password(4, Ok(Some(Secret::from("stale".to_owned()))));
    assert!(matches!(screen(&bezel, id), Screen::Unlocking(_)));
    bezel.on_password(5, Ok(None));
    assert!(matches!(screen(&bezel, id), Screen::Retry(r) if !r.rejected));
}

#[test]
fn each_sessions_events_and_replies_reach_that_session() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = live_tab(&mut bezel, "n_dc01", Some("c_admin"), 701);
    let dc02 = live_tab(&mut bezel, "n_dc02", Some("c_admin"), 702);
    bezel.on_engine(701, connected());
    assert!(matches!(screen(&bezel, dc01), Screen::Live(l) if l.state != Phase::Connecting));
    assert!(matches!(screen(&bezel, dc02), Screen::Live(l) if l.state == Phase::Connecting));
    // A rejected password on dc01, while dc02 is the current Tab, prompts in dc01's Tab.
    bezel.on_engine(701, rejected());
    assert!(matches!(screen(&bezel, dc01), Screen::Retry(_)));
    assert!(matches!(screen(&bezel, dc02), Screen::Live(_)));
    assert_eq!(bezel.active, Some(dc02));
    // Its save, made from dc01's Tab, answers dc01 even after dc01 moved to a window.
    if let Screen::Retry(retry) = screen_mut(&mut bezel, dc01) {
        retry.password = TextEdit::new("new");
    }
    bezel.retry(dc01);
    bezel.move_to_window(dc01, None);
    wait_until(&mut bezel, |b| matches!(screen(b, dc01), Screen::Live(_)));
    assert!(!bezel.session(dc01).unwrap().place.is_tab());
    assert_eq!(engine(&bezel, dc02), 702, "dc02 never noticed");
    // Events from an engine that has been replaced go nowhere.
    bezel.on_engine(701, connected());
    assert!(matches!(screen(&bezel, dc01), Screen::Live(l) if l.state == Phase::Connecting));
}

#[test]
fn a_session_moves_to_a_window_and_back_without_reconnecting() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = live_tab(&mut bezel, "n_dc01", Some("c_admin"), 701);
    let dc02 = live_tab(&mut bezel, "n_dc02", Some("c_admin"), 702);
    bezel.on_engine(702, connected());
    bezel.move_to_window(dc02, None);
    assert_eq!(bezel.active, Some(dc01), "the neighbour Tab becomes current");
    assert_eq!(bezel.tabs().count(), 1);
    assert!(matches!(screen(&bezel, dc02), Screen::Live(l) if l.engine == 702 && l.state != Phase::Connecting));
    // The Session window's turn: its Session's events still land.
    bezel.here.window = crate::windows::Window::Session(dc02);
    assert_eq!(bezel.current(), Some(dc02));
    bezel.on_engine(702, Event::State(State::Reconnecting));
    assert!(matches!(screen(&bezel, dc02), Screen::Live(l) if l.state == Phase::Reconnecting));
    bezel.move_to_main(dc02);
    bezel.here.window = crate::windows::Window::Main;
    assert_eq!(bezel.active, Some(dc02));
    assert_eq!(
        bezel.tabs().map(|s| s.id).collect::<Vec<_>>(),
        vec![dc01, dc02],
        "it comes back as the last Tab"
    );
    assert_eq!(engine(&bezel, dc02), 702, "the same connection");
}

#[test]
fn closing_a_tab_ends_its_session_and_picks_the_neighbour() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let a = live_tab(&mut bezel, "n_dc01", None, 701);
    let b = live_tab(&mut bezel, "n_dc02", None, 702);
    let c = live_tab(&mut bezel, "n_lab", None, 703);
    bezel.reveal(b);
    bezel.close(b);
    assert_eq!(bezel.active, Some(a));
    assert!(bezel.session(b).is_none());
    bezel.close(c);
    assert_eq!(bezel.active, Some(a), "closing another Tab keeps the current one");
    bezel.close(a);
    assert_eq!(bezel.active, None);
}

#[test]
fn tabs_reorder_and_step_with_the_keyboard() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let a = live_tab(&mut bezel, "n_dc01", None, 701);
    let b = live_tab(&mut bezel, "n_dc02", None, 702);
    let c = live_tab(&mut bezel, "n_lab", None, 703);
    bezel.reorder_tab(2, 0);
    assert_eq!(bezel.tabs().map(|s| s.id).collect::<Vec<_>>(), vec![c, a, b]);
    bezel.nth_tab(1);
    assert_eq!(bezel.active, Some(c));
    bezel.step_tab(-1);
    assert_eq!(bezel.active, Some(b), "stepping back from the first wraps to the last");
    bezel.nth_tab(9);
    assert_eq!(bezel.active, Some(b));
}

#[test]
fn dragging_tabs_reorders_and_tears_out_without_reconnecting() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let a = live_tab(&mut bezel, "n_dc01", None, 701);
    let b = live_tab(&mut bezel, "n_dc02", None, 702);
    let c = live_tab(&mut bezel, "n_lab", None, 703);
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    drag(&mut rt, &format!("t-{c}"), &format!("t-{a}"));
    assert_eq!(rt.state.tabs().map(|s| s.id).collect::<Vec<_>>(), vec![c, a, b]);
    drag(&mut rt, &format!("t-{c}"), "section-g_infra/section-header");
    assert!(!rt.state.session(c).unwrap().place.is_tab());
    assert_eq!(engine(&rt.state, c), 703);
}

#[test]
fn a_lone_tab_tears_out_and_escape_cancels_tab_drags() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let a = live_tab(&mut bezel, "n_dc01", None, 701);
    let b = live_tab(&mut bezel, "n_dc02", None, 702);
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    for destination in [format!("t-{b}"), "section-g_infra/section-header".into()] {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = rt.find(&format!("t-{a}")).unwrap();
        let (dx, dy) = rt.find(&destination).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(dx, dy);
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.pointer_up(dx, dy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tabs().map(|s| s.id).collect::<Vec<_>>(), [a, b]);
    }
    rt.state.close(b);
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    drag(&mut rt, &format!("t-{a}"), "section-g_infra/section-header");
    assert!(!rt.state.session(a).unwrap().place.is_tab());
    assert_eq!(engine(&rt.state, a), 701);
    assert!(rt.state.tabs().next().is_none());
}

#[test]
fn quitting_with_sessions_open_asks_first() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(Bezel::new(), crate::view::view, (800.0, 600.0), Env::new(false, 1.0));
    let mut response = None;
    rt.update(|s, tx| response = Some(crate::windows::on_quit_request(s, tx)));
    assert_eq!(response, Some(rune::QuitResponse::Quit), "nothing open, nothing to ask");
    live_tab(&mut bezel, "n_dc01", None, 701);
    let mut rt = Runtime::new(bezel, crate::view::view, (800.0, 600.0), Env::new(false, 1.0));
    rt.update(|s, tx| response = Some(crate::windows::on_quit_request(s, tx)));
    assert_eq!(response, Some(rune::QuitResponse::Defer));
    assert!(rt.state.quitting);
    rt.frame(0.0);
    assert!(rt.find("quit-confirm").is_some());
}

/// Signs in to lab, which asks each time, with Save as credential ticked.
fn sign_in_saving(bezel: &mut Bezel, password: &str) -> (SessionId, Credential) {
    bezel.open(&"n_lab".into(), Opening::Tab, false);
    let id = bezel.active.unwrap();
    let Screen::SignIn(sign_in) = screen_mut(bezel, id) else {
        panic!()
    };
    sign_in.username = TextEdit::new("administrator");
    sign_in.password = TextEdit::new(password);
    bezel.toggle_save_credential(id);
    bezel.sign_in(id);
    assert!(
        matches!(screen(bezel, id), Screen::SignIn(s) if s.error.is_some()),
        "a name is needed"
    );
    let Screen::SignIn(sign_in) = screen_mut(bezel, id) else {
        panic!()
    };
    sign_in.password = TextEdit::new(password);
    sign_in.save_name = TextEdit::new("Local admin");
    bezel.sign_in(id);
    let Screen::Live(live) = screen(bezel, id) else {
        panic!()
    };
    (id, live.signing.as_ref().unwrap().credential.clone())
}

/// The Library file, for changes "another Bezel" makes.
fn library_file(alive: &(tempfile::TempDir, std::net::TcpListener)) -> std::path::PathBuf {
    alive.0.path().join("bezel.toml")
}

/// Makes every save fail by putting a folder where the Library writes its temporary file.
fn block_saves(alive: &(tempfile::TempDir, std::net::TcpListener)) {
    std::fs::create_dir(alive.0.path().join(format!("bezel.toml.{}.tmp", std::process::id()))).unwrap();
}

#[test]
fn a_credential_saved_at_sign_in_becomes_the_connections_once_signed_in() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    let (id, saved) = sign_in_saving(&mut bezel, "typed");
    wait_until(&mut bezel, |b| snapshot(b).credentials.len() == 2);
    assert_eq!(
        (saved.name.as_str(), saved.username.as_str()),
        ("Local admin", "administrator")
    );
    assert_eq!(secrets.get(&saved.id), Some(Secret::from("typed".to_owned())));
    let lab = ConnectionId::from("n_lab");
    assert_eq!(snapshot(&bezel).connection(&lab).unwrap().credential, None);
    let engine = engine(&bezel, id);
    bezel.on_engine(engine, connected());
    wait_until(&mut bezel, |b| {
        snapshot(b).connection(&lab).unwrap().credential == Some(saved.id.clone())
    });
}

#[test]
fn a_rejected_password_saved_at_sign_in_is_corrected_in_that_credential() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    let (id, saved) = sign_in_saving(&mut bezel, "typo");
    // The server answers before the Keychain has stored the new Credential's password.
    bezel.on_engine(engine(&bezel, id), rejected());
    let Screen::Retry(retry) = screen_mut(&mut bezel, id) else {
        panic!("expected the wrong-password prompt for the new Credential");
    };
    assert_eq!(retry.credential.id, saved.id);
    assert!(retry.saving(), "the prompt waits for the Credential to be saved");
    retry.password = TextEdit::new("right");
    bezel.retry(id);
    wait_until(&mut bezel, |b| matches!(screen(b, id), Screen::Retry(r) if !r.saving()));
    bezel.retry(id);
    wait_until(&mut bezel, |b| matches!(screen(b, id), Screen::Live(_)));
    assert_eq!(secrets.get(&saved.id), Some(Secret::from("right".to_owned())));
    bezel.on_engine(engine(&bezel, id), connected());
    wait_until(&mut bezel, |b| {
        snapshot(b).connection(&"n_lab".into()).unwrap().credential == Some(saved.id.clone())
    });
}

#[test]
fn a_credential_refused_after_its_sign_in_was_rejected_falls_back_to_typing() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    block_saves(&_alive);
    let (id, _) = sign_in_saving(&mut bezel, "typo");
    bezel.on_engine(engine(&bezel, id), rejected());
    assert!(matches!(screen(&bezel, id), Screen::Retry(_)));
    wait_until(&mut bezel, |b| matches!(screen(b, id), Screen::SignIn(_)));
    let Screen::SignIn(sign_in) = screen(&bezel, id) else {
        panic!()
    };
    assert_eq!(sign_in.username.text, "administrator");
    assert!(sign_in.error.as_deref().is_some_and(|e| e.contains("not saved")));
    assert_eq!(snapshot(&bezel).credentials.len(), 1);
}

#[test]
fn save_and_retry_for_a_credential_deleted_meanwhile_falls_back_to_the_sign_in_sheet() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    let id = live_tab(&mut bezel, "n_dc01", Some("c_admin"), 700);
    bezel.on_engine(700, rejected());
    // Another Bezel deletes the Credential before this one has heard.
    let mut other = Store_::open(library_file(&_alive), secrets.clone()).unwrap();
    other.apply(Change::DeleteCredential("c_admin".into())).unwrap();
    if let Screen::Retry(retry) = screen_mut(&mut bezel, id) {
        retry.password = TextEdit::new("new");
    }
    bezel.retry(id);
    wait_until(&mut bezel, |b| matches!(screen(b, id), Screen::SignIn(_)));
    let Screen::SignIn(sign_in) = screen(&bezel, id) else {
        panic!()
    };
    assert_eq!(sign_in.error.as_deref(), Some(DELETED));
    assert_eq!(secrets.get(&"c_admin".into()), None);
}

#[test]
fn the_credentials_sheet_follows_the_library_and_keeps_passwords_to_their_account() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    let mut other = Store_::open(library_file(&_alive), secrets.clone()).unwrap();
    let admin = snapshot(&bezel).credential(&"c_admin".into()).unwrap().clone();
    let rename_user = |from: &Credential, to: &str| Change::EditCredential {
        original: from.clone(),
        edited: Credential {
            username: to.into(),
            ..from.clone()
        },
        password: None,
        today: today(),
    };
    let sheet = |b: &Bezel| match &b.sheet {
        Some(Sheet::Credentials(sheet)) => (
            sheet.name.text.clone(),
            sheet.username.text.clone(),
            sheet.password.text.clone(),
            sheet.saving(),
            sheet.error.clone(),
        ),
        _ => panic!(),
    };
    bezel.open_credentials(None);
    other.apply(rename_user(&admin, r"CORP\bob")).unwrap();
    // Saving only a new name keeps Bob, and the form shows Bob from then on.
    if let Some(Sheet::Credentials(sheet)) = &mut bezel.sheet {
        sheet.name = TextEdit::new("Admin");
    }
    bezel.save_credential();
    wait_until(&mut bezel, |b| !sheet(b).3);
    assert_eq!(
        sheet(&bezel),
        ("Admin".into(), r"CORP\bob".into(), String::new(), false, None)
    );
    // A password typed for Bob is refused once the account became Carol, and cleared.
    let bob = snapshot(&bezel).credential(&"c_admin".into()).unwrap().clone();
    other.apply(rename_user(&bob, r"CORP\carol")).unwrap();
    if let Some(Sheet::Credentials(sheet)) = &mut bezel.sheet {
        sheet.password = TextEdit::new("bobs");
    }
    bezel.save_credential();
    wait_until(&mut bezel, |b| !sheet(b).3);
    let (_, username, password, _, error) = sheet(&bezel);
    assert_eq!((username.as_str(), password.as_str()), (r"CORP\carol", ""));
    assert!(error.is_some());
    assert_eq!(secrets.get(&"c_admin".into()), Some(Secret::from("old".to_owned())));
}

#[test]
fn the_connection_sheet_shows_a_host_changed_elsewhere_instead_of_overwriting_it() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let mut other = Store_::open(library_file(&_alive), MemorySecrets::default()).unwrap();
    let dc01 = snapshot(&bezel).connection(&"n_dc01".into()).unwrap().clone();
    bezel.edit_connection(&dc01.id);
    other
        .apply(Change::EditConnection {
            original: dc01.clone(),
            edited: Connection {
                host: "dc01-b.corp.lan".into(),
                ..dc01.clone()
            },
        })
        .unwrap();
    if let Some(Sheet::Connection(form)) = &mut bezel.sheet {
        form.host = TextEdit::new(format!("dc01-c.corp.lan:{}", dc01.port));
        form.name = TextEdit::new("primary");
    }
    bezel.save_connection();
    wait_until(
        &mut bezel,
        |b| matches!(&b.sheet, Some(Sheet::Connection(f)) if f.error.is_some()),
    );
    let Some(Sheet::Connection(form)) = &bezel.sheet else {
        panic!()
    };
    let shown = format!("dc01-b.corp.lan:{}", dc01.port);
    assert_eq!(
        (form.host.text.as_str(), form.name.text.as_str()),
        (shown.as_str(), "primary")
    );
    bezel.save_connection();
    wait_until(&mut bezel, |b| b.sheet.is_none());
    let saved = snapshot(&bezel).connection(&dc01.id).unwrap();
    assert_eq!(
        (saved.host.as_str(), saved.name.as_str()),
        ("dc01-b.corp.lan", "primary")
    );
}

#[test]
fn the_wrong_password_prompt_follows_its_credentials_account() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    let mut other = Store_::open(library_file(&_alive), secrets.clone()).unwrap();
    let id = live_tab(&mut bezel, "n_dc01", Some("c_admin"), 700);
    bezel.on_engine(700, rejected());
    let Screen::Retry(retry) = screen_mut(&mut bezel, id) else {
        panic!()
    };
    retry.password = TextEdit::new("alices");
    let admin = retry.credential.clone();
    other
        .apply(Change::EditCredential {
            original: admin.clone(),
            edited: Credential {
                username: r"CORP\bob".into(),
                ..admin
            },
            password: None,
            today: today(),
        })
        .unwrap();
    bezel.retry(id);
    wait_until(&mut bezel, |b| matches!(screen(b, id), Screen::Retry(r) if !r.saving()));
    let Screen::Retry(retry) = screen(&bezel, id) else {
        panic!()
    };
    assert_eq!(retry.credential.username, r"CORP\bob");
    assert!(retry.password.text.is_empty() && retry.error.is_some());
    assert_eq!(secrets.get(&"c_admin".into()), Some(Secret::from("old".to_owned())));
}

#[test]
fn a_new_credential_refused_for_its_id_stays_new() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    bezel.open_credentials(None);
    bezel.new_credential();
    if let Some(Sheet::Credentials(sheet)) = &mut bezel.sheet {
        sheet.selected = Selected::New("c_admin".into());
        sheet.name = TextEdit::new("Lab");
        sheet.username = TextEdit::new("labadmin");
        sheet.password = TextEdit::new("lab");
    }
    bezel.save_credential();
    wait_until(
        &mut bezel,
        |b| matches!(&b.sheet, Some(Sheet::Credentials(s)) if !s.saving()),
    );
    let Some(Sheet::Credentials(sheet)) = &bezel.sheet else {
        panic!()
    };
    assert!(matches!(&sheet.selected, Selected::New(id) if id.as_str() != "c_admin"));
    assert_eq!(sheet.name.text, "Lab");
    assert_eq!(secrets.get(&"c_admin".into()), Some(Secret::from("old".to_owned())));
}

#[test]
fn a_new_host_saved_as_a_connection_becomes_that_connections_session() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let address = Address::parse("fs09.corp.lan:3390").unwrap();
    let id = bezel.open_host(address.clone(), Opening::Tab);
    bezel.save_as_connection(id);
    let Some(Sheet::Connection(form)) = &bezel.sheet else {
        panic!("the New connection sheet")
    };
    assert_eq!(form.host.text, "fs09.corp.lan:3390");
    bezel.save_connection();
    wait_until(&mut bezel, |b| b.sheet.is_none());
    let session = bezel.session(id).unwrap();
    let saved = snapshot(&bezel).connections.iter().find(|c| c.name == "fs09").unwrap();
    assert_eq!(session.to.connection.as_ref(), Some(&saved.id));
    assert_eq!(session.to.name, "fs09");
}

/// Rune refuses to show a menu with an empty or repeated item ID.
fn assert_shows(menu: &rune::PopupMenu) {
    fn ids(menu: &rune::PopupMenu, out: &mut Vec<String>) {
        for entry in menu.entries() {
            match entry {
                rune::PopupEntry::Item(item) => out.push(item.id().to_owned()),
                rune::PopupEntry::Submenu { menu, .. } => ids(menu, out),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    ids(menu, &mut all);
    let unique: std::collections::HashSet<&String> = all.iter().collect();
    assert!(
        all.iter().all(|id| !id.is_empty()) && unique.len() == all.len(),
        "{all:?}"
    );
}

fn double_click(rt: &mut Runtime<Bezel>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<Bezel>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// Opens the picker and answers its menu with the item titled `title`.
fn pick(rt: &mut Runtime<Bezel>, key: &str, title: &str) {
    press(rt, &format!("{key}-trigger"));
    let menu = rt.popup_menu().expect("the picker asked for a menu");
    assert_shows(menu);
    let id = menu
        .entries()
        .iter()
        .find_map(|entry| match entry {
            rune::PopupEntry::Item(item) if item.title() == title => Some(item.id().to_owned()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {title}"));
    rt.resolve_popup(Some(&id)).unwrap();
    rt.frame(1.0 / 60.0);
}

#[test]
fn pickers_offer_menus_rune_shows_and_set_what_is_picked() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    bezel.edit_connection(&"n_dc01".into());
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    pick(&mut rt, "connection-group", "File servers");
    pick(&mut rt, "connection-credential", "Ask each time");
    let Some(Sheet::Connection(form)) = &rt.state.sheet else {
        panic!()
    };
    assert_eq!((&form.group, &form.credential), (&Some("g_files".into()), &None));
    pick(&mut rt, "connection-group", "Ungrouped");
    pick(&mut rt, "connection-credential", "Domain admin");
    let Some(Sheet::Connection(form)) = &rt.state.sheet else {
        panic!()
    };
    assert_eq!((&form.group, &form.credential), (&None, &Some("c_admin".into())));
}

#[test]
fn context_menus_offer_menus_rune_shows() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = live_tab(&mut bezel, "n_dc01", None, 701);
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    for key in ["n_dc01", "section-g_infra/section-header", &format!("t-{dc01}")] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_shows(rt.popup_menu().expect("a context menu"));
        rt.resolve_popup(None).unwrap();
        rt.frame(1.0 / 60.0);
    }
    press(&mut rt, &format!("more-{dc01}"));
    assert_shows(rt.popup_menu().expect("the … menu"));
    rt.resolve_popup(None).unwrap();
    let (x, y) = rt.find("n_lab").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    let move_to_files = rt
        .popup_menu()
        .and_then(|menu| {
            menu.entries().iter().find_map(|entry| match entry {
                rune::PopupEntry::Submenu { menu, .. } => menu.entries().iter().find_map(|e| match e {
                    rune::PopupEntry::Item(item) if item.title() == "File servers" => Some(item.id().to_owned()),
                    _ => None,
                }),
                _ => None,
            })
        })
        .unwrap();
    rt.resolve_popup(Some(&move_to_files)).unwrap();
    rt.frame(1.0 / 60.0);
    settle(&mut rt, |b| {
        snapshot(b).connection(&"n_lab".into()).unwrap().group == Some("g_files".into())
    });
}

#[test]
fn the_connection_sheet_adds_and_keeps_its_input_when_a_save_is_refused() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    bezel.new_connection(Some("g_files".into()));
    if let Some(Sheet::Connection(form)) = &mut bezel.sheet {
        form.host = TextEdit::new("fs01.corp.lan:3390");
    }
    bezel.save_connection();
    wait_until(&mut bezel, |b| b.sheet.is_none());
    let fs01 = snapshot(&bezel).connections.iter().find(|c| c.name == "fs01").unwrap();
    assert_eq!((fs01.port, &fs01.group), (3390, &Some(GroupId::from("g_files"))));

    bezel.edit_connection(&"n_lab".into());
    bezel.apply(Change::DeleteConnection("n_lab".into()));
    bezel.save_connection();
    wait_until(
        &mut bezel,
        |b| matches!(&b.sheet, Some(Sheet::Connection(f)) if f.error.is_some()),
    );
}

#[test]
fn deleting_a_credential_makes_its_connections_ask() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    bezel.open_credentials(None);
    bezel.ask_delete(Delete::Credential("c_admin".into()));
    bezel.delete();
    wait_until(&mut bezel, |b| snapshot(b).credentials.is_empty());
    assert_eq!(snapshot(&bezel).connection(&"n_dc01".into()).unwrap().credential, None);
    assert_eq!(secrets.get(&"c_admin".into()), None);
}

#[test]
fn clear_all_forgets_every_trusted_certificate() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    for host in ["dc01.corp.lan", "dc02.corp.lan"] {
        let certificate = bezel_core::trust::Certificate {
            sha256: bezel_core::trust::Fingerprint::of(host.as_bytes()),
            subject: host.into(),
            issuer: host.into(),
            self_signed: true,
            not_before: today(),
            not_after: today(),
        };
        bezel.apply(Change::RememberCertificate {
            certificate: TrustedCertificate::new(host, 3389, &certificate, today()),
            replacing: None,
        });
    }
    wait_until(&mut bezel, |b| snapshot(b).trusted_certificates.len() == 2);
    bezel.open_certificates();
    bezel.ask_delete(Delete::Certificates);
    bezel.delete();
    wait_until(&mut bezel, |b| snapshot(b).trusted_certificates.is_empty());
    assert!(matches!(bezel.sheet, Some(Sheet::Certificates(_))));
}

#[test]
fn the_credentials_sheet_changes_a_password_for_every_connection() {
    let Fixture {
        mut bezel,
        secrets,
        _alive,
    } = fixture();
    bezel.open_credentials(None);
    if let Some(Sheet::Credentials(sheet)) = &mut bezel.sheet {
        sheet.password = TextEdit::new("changed");
    }
    bezel.save_credential();
    wait_until(
        &mut bezel,
        |b| matches!(&b.sheet, Some(Sheet::Credentials(s)) if !s.saving()),
    );
    assert_eq!(secrets.get(&"c_admin".into()), Some(Secret::from("changed".to_owned())));
}

fn drag(rt: &mut Runtime<Bezel>, from: &str, to: &str) {
    let (x, y) = rt.find(from).unwrap();
    let (tx, ty) = rt.find(to).unwrap();
    rt.pointer_down(x, y);
    for step in 1..=10 {
        let t = step as f32 / 10.0;
        rt.pointer_move(x + (tx - x) * t, y + (ty - y) * t);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(tx, ty);
    rt.frame(1.0 / 60.0);
}

/// Waits on the Store as the window's poll would, then draws what it brought.
fn settle(rt: &mut Runtime<Bezel>, done: impl Fn(&Bezel) -> bool) {
    wait_until(&mut rt.state, done);
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn the_arrows_select_connections_and_return_opens_the_selected_one() {
    let Fixture { bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    press(&mut rt, "n_dc01");
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sessions.is_empty(), "the arrows only select");
    enter(&mut rt, Mods::default());
    let tab = rt.state.active.expect("Return opened a Tab");
    assert_eq!(rt.state.session(tab).unwrap().to.name, "dc02");
}

#[test]
fn dragging_moves_connections_between_groups_and_reorders_groups() {
    let Fixture { bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    drag(&mut rt, "n_lab", "section-g_files");
    settle(&mut rt, |b| {
        snapshot(b).connection(&"n_lab".into()).unwrap().group == Some("g_files".into())
    });
    assert!(rt.state.sessions.is_empty(), "a drag is not a click");
    press(&mut rt, "sidebar-sort");
    settle(&mut rt, |b| {
        snapshot(b).settings.sidebar_sort == bezel_core::library::SidebarSort::Custom
    });
    drag(
        &mut rt,
        "section-g_files/section-header",
        "section-g_infra/section-header",
    );
    settle(&mut rt, |b| snapshot(b).groups[0].id == GroupId::from("g_files"));
    let (x, y) = rt.find("n_dc01/actions/edit").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(
        matches!(&rt.state.sheet, Some(Sheet::Connection(f)) if f.editing.as_ref().is_some_and(|c| c.id.as_str() == "n_dc01"))
    );
    assert!(
        rt.state.sessions.is_empty(),
        "the hover action is not a click on the row"
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sheet.is_none());
    // The sheet fades out before the sidebar takes clicks again.
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    press(&mut rt, "n_lab");
    assert!(rt.state.sessions.is_empty(), "one click only selects");
    rt.frame(1.0);
    double_click(&mut rt, "n_lab");
    let tab = rt.state.active.expect("lab opened in a Tab");
    assert!(matches!(screen(&rt.state, tab), Screen::SignIn(_)));
    assert_eq!(rt.state.session(tab).unwrap().to.name, "lab");
}

#[test]
fn sidebar_sort_toggle_preserves_dragged_order_and_dragging_does_not_open_a_session() {
    use bezel_core::library::SidebarSort;

    let Fixture { bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    press(&mut rt, "sidebar-sort");
    settle(&mut rt, |b| snapshot(b).settings.sidebar_sort == SidebarSort::Custom);
    drag(&mut rt, "n_dc01", "n_dc02");
    settle(&mut rt, |b| {
        snapshot(b).sections()[0].connections[0].id.as_str() == "n_dc02"
    });
    assert!(rt.state.sessions.is_empty());
    press(&mut rt, "sidebar-sort");
    settle(&mut rt, |b| {
        snapshot(b).settings.sidebar_sort == SidebarSort::Alphabetical
    });
    assert_eq!(snapshot(&rt.state).sections()[1].connections[0].id.as_str(), "n_dc01");
    press(&mut rt, "sidebar-sort");
    settle(&mut rt, |b| snapshot(b).settings.sidebar_sort == SidebarSort::Custom);
    assert_eq!(snapshot(&rt.state).sections()[0].connections[0].id.as_str(), "n_dc02");
    let saved = Store_::open(library_file(&_alive), MemorySecrets::default())
        .unwrap()
        .snapshot();
    assert_eq!(&saved, snapshot(&rt.state));
}

#[test]
fn sidebar_drag_scrolls_to_offscreen_connections_and_escape_keeps_the_order() {
    use bezel_core::library::SidebarSort;

    let Fixture { mut bezel, _alive, .. } = fixture();
    for index in 0..35 {
        bezel.apply(Change::AddConnection(Connection {
            id: format!("n_extra{index}").as_str().into(),
            name: format!("Extra {index}"),
            host: "localhost".into(),
            port: 3389,
            credential: None,
            group: Some("g_infra".into()),
        }));
    }
    bezel.toggle_sidebar_sort();
    wait_until(&mut bezel, |b| snapshot(b).settings.sidebar_sort == SidebarSort::Custom);
    let original = snapshot(&bezel).clone();
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let (x, y) = rt.find("n_dc01").unwrap();
    let ([_, top, _, height], _) = rt.presented("sidebar-scroll").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x, top + height - 4.0);
    for _ in 0..240 {
        rt.frame(1.0 / 60.0);
    }
    let last_y = rt.find("n_extra34").unwrap().1;
    assert!(
        last_y >= top && last_y < top + height,
        "the bottom row at {last_y} must scroll into the viewport {top}..{}",
        top + height
    );
    assert!(rt.state.dragging.is_some());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.pointer_up(x, top + height - 4.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.dragging.is_none());
    assert_eq!(snapshot(&rt.state), &original);
    assert!(rt.state.sessions.is_empty());
}

fn command(c: char) -> KeyEvent {
    KeyEvent {
        key: Key::Command(c),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    }
}

/// A key no control took, as Rune hands it to `AppSpec::on_key` (a test `Runtime` has none).
fn shortcut(rt: &mut Runtime<Bezel>, event: KeyEvent) {
    let mut taken = false;
    rt.update(|s, tx| taken = s.on_key(&event, tx));
    assert!(taken, "{event:?} is a Bezel shortcut");
    rt.frame(1.0 / 60.0);
}

fn typed(rt: &mut Runtime<Bezel>, text: &str) {
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
}

fn enter(rt: &mut Runtime<Bezel>, mods: Mods) {
    rt.key(KeyEvent { key: Key::Enter, mods });
    rt.frame(1.0 / 60.0);
}

#[test]
fn five_sessions_open_from_the_keyboard() {
    let Fixture { bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    // dc01, dc02, another dc01 (⌥ on the open one), a New host, and lab in a Session window.
    let steps: [(&str, Mods); 5] = [
        ("dc01", Mods::default()),
        ("dc02", Mods::default()),
        (
            "dc01",
            Mods {
                alt: true,
                ..Mods::default()
            },
        ),
        ("127.0.0.1:1", Mods::default()),
        (
            "lab",
            Mods {
                cmd: true,
                logo: true,
                ..Mods::default()
            },
        ),
    ];
    for (query, mods) in steps {
        shortcut(&mut rt, command('k'));
        typed(&mut rt, query);
        assert_eq!(rt.state.here.palette.query.text, query, "⌘K focuses the palette");
        enter(&mut rt, mods);
        assert!(!rt.state.here.palette.open);
    }
    let names: Vec<&str> = rt.state.sessions.iter().map(|s| s.to.name.as_str()).collect();
    assert_eq!(names, vec!["dc01", "dc02", "dc01", "127.0.0.1", "lab"]);
    assert_eq!(rt.state.tabs().count(), 4);
    assert!(!rt.state.sessions[4].place.is_tab(), "⌘Return opens a Session window");
    // ⌘1 goes back to the first Tab.
    shortcut(&mut rt, command('1'));
    assert_eq!(rt.state.active, Some(rt.state.sessions[0].id));
}

#[test]
fn the_empty_panel_connects_to_a_new_host_from_its_field() {
    let Fixture { bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    press(&mut rt, "palette-input");
    typed(&mut rt, "10.0.0.5");
    assert!(rt.find("palette-new-host").is_some(), "matches show under the field");
    enter(&mut rt, Mods::default());
    let tab = rt.state.active.expect("a Tab");
    assert_eq!(rt.state.session(tab).unwrap().to.name, "10.0.0.5");
    assert!(matches!(screen(&rt.state, tab), Screen::SignIn(_)));
}

#[test]
fn full_screen_hides_the_sidebar_and_tab_row_until_the_top_edge() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    live_tab(&mut bezel, "n_dc01", None, 701);
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.set_full_screen(true);
    rt.frame(0.0);
    assert!(rt.find("sidebar-column").is_none());
    assert!(rt.find("tabs").is_none());
    let mut show = command('s');
    show.mods.ctrl = true;
    shortcut(&mut rt, show);
    assert!(rt.find("connection-overlay").is_some());
    press(&mut rt, "list-close");
    assert!(rt.find("connection-overlay").is_none());
    let (x, y) = rt.find("reveal-edge").expect("the top edge");
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("tabs").is_some(), "the tab row shows at the top edge");
    rt.pointer_move(x, 400.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("tabs").is_none());
}

/// A few frames into pinning (or unpinning), the sidebar is partway in (or out) from the left
/// edge and the panel partway across, moving the same way.
fn assert_slides(rt: &mut Runtime<Bezel>, opening: bool) {
    let mut last: Option<(f32, f32)> = None;
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
        let sidebar = rt
            .presented("sidebar-column")
            .expect("the sidebar, entering or leaving")
            .0[0];
        let panel = rt.presented("panel").unwrap().0[0];
        assert!(
            -crate::sidebar::WIDTH < sidebar && sidebar < 0.0,
            "the sidebar is partway: {sidebar}"
        );
        assert!(
            8.0 < panel && panel < crate::sidebar::WIDTH,
            "the panel is partway: {panel}"
        );
        if let Some((sidebar_before, panel_before)) = last {
            assert_eq!(sidebar > sidebar_before, opening);
            assert_eq!(panel > panel_before, opening);
        }
        last = Some((sidebar, panel));
    }
}

#[test]
fn the_auto_hidden_sidebar_slides_out_at_the_left_edge_without_resizing_the_desktop() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let a = live_tab(&mut bezel, "n_dc01", None, 701);
    let b = live_tab(&mut bezel, "n_dc02", None, 702);
    bezel.on_engine(701, connected());
    bezel.on_engine(702, connected());
    let mut rt = Runtime::new(bezel, crate::view::view, (800.0, 500.0), Env::new(false, 1.0));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    let pinned = rt.state.area_of(Window::Main).unwrap();
    shortcut(&mut rt, command(','));
    rt.state.set_setting(Setting::Sidebar(SidebarMode::AutoHidden));
    settle(&mut rt, |b| snapshot(b).settings.sidebar == SidebarMode::AutoHidden);
    assert_eq!(
        rt.state.area_of(Window::Main),
        Some(pinned),
        "Settings didn't resize the Session"
    );
    press(&mut rt, "settings-back");
    assert!(!rt.state.settings.open, "Back leaves the page");
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    let full = rt.state.area_of(Window::Main).unwrap();
    assert!(
        full.width > pinned.width,
        "{full:?} after {pinned:?}, layout: {:?}",
        rt.presented("area")
    );
    assert!(rt.find("sidebar-column").is_none());

    let (x, y) = rt.find("sidebar-edge").expect("the left edge");
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("sidebar-peek").is_some(),
        "the left edge slides the sidebar out"
    );
    let (rx, ry) = rt.find("n_dc01").expect("the list");
    rt.pointer_move(rx, ry);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("sidebar-peek").is_some(),
        "it stays while the pointer is over it"
    );
    assert_eq!(rt.state.area_of(Window::Main), Some(full));
    rt.pointer_move(600.0, 300.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.find("sidebar-peek").is_none(), "leaving it slides it away");

    rt.pointer_move(x, y);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let (rx, ry) = rt.find("n_dc01").unwrap();
    rt.pointer_move(rx, ry);
    press(&mut rt, "n_dc01");
    assert_eq!(rt.state.active, Some(b), "one click only selects");
    rt.frame(1.0);
    double_click(&mut rt, "n_dc01");
    assert_eq!(rt.state.active, Some(a));
    assert!(!rt.state.list.peek, "picking a Connection slides it away");
    assert_eq!(rt.state.tabs().map(|s| s.id).collect::<Vec<_>>(), [a, b]);
    assert_eq!(engine(&rt.state, a), 701);
    assert_eq!(
        Store_::open(library_file(&_alive), MemorySecrets::default())
            .unwrap()
            .snapshot()
            .settings
            .sidebar,
        SidebarMode::AutoHidden
    );

    // The title bar button pins it again, sliding it in, and the desktop gives it its room.
    press(&mut rt, "sidebar-toggle");
    assert_slides(&mut rt, true);
    settle(&mut rt, |b| snapshot(b).settings.sidebar == SidebarMode::Pinned);
    assert!(rt.find("sidebar-column").is_some());
    assert!(rt.find("sidebar-edge").is_none());
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.area_of(Window::Main), Some(pinned));
    press(&mut rt, "sidebar-toggle");
    assert_slides(&mut rt, false);
    settle(&mut rt, |b| snapshot(b).settings.sidebar == SidebarMode::AutoHidden);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.area_of(Window::Main), Some(full));
    // ⌃⌘S does the same, showing the change before the Store saves it.
    let mut toggle = command('s');
    toggle.mods.ctrl = true;
    shortcut(&mut rt, toggle);
    assert!(rt.state.pinned());
    settle(&mut rt, |b| snapshot(b).settings.sidebar == SidebarMode::Pinned);
}

#[test]
fn a_crowded_strip_reveals_the_keyboard_selection_and_menu_moves_keep_the_engine() {
    use rune::PhysicalKeyCode as K;
    let Fixture { mut bezel, _alive, .. } = fixture();
    let ids: Vec<_> = (701..714)
        .map(|engine| {
            let id = live_tab(&mut bezel, "n_dc01", None, engine);
            bezel.on_engine(engine, connected());
            id
        })
        .collect();
    bezel.activate(ids[0]);
    let mut rt = Runtime::new(bezel, crate::view::view, (640.0, 420.0), Env::new(false, 2.0));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.find("all-tabs").is_some());
    let last = ids[12];
    rt.physical_input(physical(K::Digit9, command('9').mods));
    for _ in 0..45 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.active, Some(last));
    let visible = |rt: &Runtime<Bezel>, id| {
        let ([x, _, width, _], _) = rt.presented("tabs-scroll").unwrap();
        let (center, _) = rt.find(&format!("t-{id}")).unwrap();
        assert!(
            (x..x + width).contains(&center),
            "tab center {center} outside {x} + {width}"
        );
    };
    visible(&rt, last);
    press(&mut rt, "all-tabs");
    rt.resolve_popup(Some(&ids[0].to_string())).unwrap();
    for _ in 0..45 {
        rt.frame(1.0 / 60.0);
    }
    visible(&rt, ids[0]);
    rt.set_viewport((1024.0, 680.0), 1.0);
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let area = rt.state.area_of(Window::Main).unwrap();
    assert!(area.width > 700.0 && area.scale == 1.0);
    let (x, y) = rt.find(&format!("t-{}", ids[0])).unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    rt.resolve_popup(Some("window")).unwrap();
    assert!(!rt.state.session(ids[0]).unwrap().place.is_tab());
    rt.state.here.window = Window::Session(ids[0]);
    let mut rt = Runtime::new(rt.state, crate::view::view, (640.0, 420.0), Env::new(false, 1.0));
    rt.frame(0.0);
    press(&mut rt, &format!("more-{}", ids[0]));
    rt.resolve_popup(Some("move")).unwrap();
    assert_eq!(rt.state.active, Some(ids[0]));
    assert_eq!(rt.state.tabs().last().unwrap().id, ids[0]);
    assert_eq!(engine(&rt.state, ids[0]), 701);
}

#[test]
fn switching_while_signing_in_preserves_each_form_and_last_close_returns_to_typing() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let a = bezel.open_host(Address::parse("127.0.0.1:1").unwrap(), Opening::Tab);
    let mut rt = Runtime::new(bezel, crate::view::view, (640.0, 420.0), Env::new(false, 1.0));
    rt.frame(0.0);
    typed(&mut rt, "alice");
    double_click(&mut rt, "n_lab");
    typed(&mut rt, "bob");
    let b = rt.state.active.unwrap();
    assert_ne!(a, b);
    press(&mut rt, &format!("t-{a}"));
    assert_eq!(rt.state.active, Some(a));
    assert!(matches!(screen(&rt.state, a), Screen::SignIn(s) if s.username.text == "alice"));
    assert!(matches!(screen(&rt.state, b), Screen::SignIn(s) if s.username.text == "bob"));
    shortcut(&mut rt, command('w'));
    shortcut(&mut rt, command('w'));
    typed(&mut rt, "localhost");
    assert_eq!(rt.state.here.palette.query.text, "localhost");
}

#[test]
fn a_session_window_draws_its_session_with_its_own_title_bar() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = live_tab(&mut bezel, "n_dc01", None, 701);
    bezel.move_to_window(dc01, None);
    bezel.here.window = crate::windows::Window::Session(dc01);
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(rt.find("session-titlebar").is_some());
    assert!(rt.find("sidebar-column").is_none() && rt.find("tabs").is_none());
    press(&mut rt, "move-to-main");
    assert!(rt.state.session(dc01).unwrap().place.is_tab());
    assert_eq!(rt.state.active, Some(dc01));
}

/// Holds Shift in the Session's keyboard, as a desktop that saw Shift go down would.
fn hold_shift(bezel: &mut Bezel, id: SessionId) {
    let Screen::Live(live) = screen_mut(bezel, id) else {
        panic!()
    };
    live.keyboard.key(Scancode::SHIFT_LEFT, true);
}

fn holds_keys(bezel: &mut Bezel, id: SessionId) -> bool {
    let Screen::Live(live) = screen_mut(bezel, id) else {
        panic!()
    };
    !live.keyboard.release_all().is_empty()
}

#[test]
fn switching_tabs_lets_go_of_the_keys_the_old_tab_held() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let a = live_tab(&mut bezel, "n_dc01", None, 701);
    let b = live_tab(&mut bezel, "n_dc02", None, 702);
    hold_shift(&mut bezel, b);
    bezel.reveal(a);
    assert!(
        !holds_keys(&mut bezel, b),
        "dc02's desktop left the tree with Shift down"
    );
    hold_shift(&mut bezel, a);
    bezel.step_tab(1);
    assert!(!holds_keys(&mut bezel, a));
    hold_shift(&mut bezel, b);
    bezel.reveal(b);
    assert!(holds_keys(&mut bezel, b), "staying on the Tab keeps its keys");
}

#[test]
fn a_rejected_one_off_sign_in_asks_again_for_its_own_account() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let alice = live_tab(&mut bezel, "n_dc01", None, 701);
    if let Screen::Live(live) = screen_mut(&mut bezel, alice) {
        live.username = r"CORP\alice".into();
    }
    // Bob signed in somewhere else since.
    bezel.last_username = r"CORP\bob".into();
    bezel.on_engine(701, rejected());
    let Screen::SignIn(sign_in) = screen(&bezel, alice) else {
        panic!()
    };
    assert_eq!(sign_in.username.text, r"CORP\alice");
}

#[test]
fn a_wrong_password_prompt_for_a_credential_deleted_meanwhile_is_the_sign_in_sheet() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let id = live_tab(&mut bezel, "n_dc01", Some("c_admin"), 700);
    bezel.apply(Change::DeleteCredential("c_admin".into()));
    wait_until(&mut bezel, |b| snapshot(b).credentials.is_empty());
    bezel.on_engine(700, rejected());
    let Screen::SignIn(sign_in) = screen(&bezel, id) else {
        panic!("no prompt for a Credential that is gone")
    };
    assert_eq!(sign_in.error.as_deref(), Some(DELETED));
    assert_eq!(sign_in.username.text, r"CORP\admin.max");
}

#[test]
fn opening_a_connection_prefers_its_open_session_over_one_that_ended() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let first = live_tab(&mut bezel, "n_dc01", None, 701);
    let second = live_tab(&mut bezel, "n_dc01", None, 702);
    bezel.on_engine(
        701,
        Event::State(State::Disconnected(Ended {
            message: "dc01 dropped".into(),
            details: String::new(),
            by_user: false,
        })),
    );
    bezel.reveal(first);
    bezel.open(&"n_dc01".into(), Opening::Tab, false);
    assert_eq!(bezel.active, Some(second));
    assert!(matches!(screen(&bezel, first), Screen::Ended(_)));
    assert_eq!(engine(&bezel, second), 702);
    // With only the ended one left, opening it in a window signs in again there.
    bezel.close(second);
    bezel.open(&"n_dc01".into(), Opening::Window, false);
    assert!(!bezel.session(first).unwrap().place.is_tab());
    assert!(!matches!(screen(&bezel, first), Screen::Ended(_)));
}

#[test]
fn a_session_window_forgets_its_size_when_it_goes() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let id = live_tab(&mut bezel, "n_dc01", None, 701);
    bezel.move_to_window(id, None);
    let view = View {
        width: 800.0,
        height: 600.0,
        scale: 2.0,
    };
    bezel.areas.push((crate::windows::Window::Session(id), view));
    bezel.move_to_main(id);
    bezel.move_to_window(id, None);
    assert_eq!(bezel.area_of(crate::windows::Window::Session(id)), None);
}

#[test]
fn the_empty_connect_box_chooses_nothing_it_does_not_show() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    assert!(!bezel.palette_key(&enter, &mut Tx::default()));
    assert!(bezel.sessions.is_empty());
    bezel.here.palette.query = TextEdit::new("dc01");
    assert!(bezel.palette_key(&enter, &mut Tx::default()));
    assert_eq!(bezel.sessions.len(), 1);
}

#[test]
fn managing_from_another_window_keeps_the_form_already_open() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    bezel.edit_connection(&"n_dc01".into());
    if let Some(Sheet::Connection(form)) = &mut bezel.sheet {
        form.name = TextEdit::new("draft");
    }
    let id = live_tab(&mut bezel, "n_dc02", None, 702);
    bezel.move_to_window(id, None);
    bezel.here.window = crate::windows::Window::Session(id);
    for (query, item) in [
        ("dc02", crate::palette::Item::Edit("n_dc02".into())),
        ("cred", crate::palette::Item::Credentials),
    ] {
        bezel.here.palette.open = true;
        bezel.here.palette.query = TextEdit::new(query);
        let rows = crate::palette::rows(query, &bezel.sessions, bezel.library.ready());
        let index = rows.iter().position(|r| r.item == item).expect("the row");
        bezel.choose(index, crate::palette::How::Return);
    }
    let Some(Sheet::Connection(form)) = &bezel.sheet else {
        panic!("the draft's sheet is still open")
    };
    assert_eq!(form.name.text, "draft");
    assert_eq!(form.editing.as_ref().map(|c| c.id.as_str()), Some("n_dc01"));
}

#[test]
fn a_refused_credential_assignment_is_reported_on_its_session() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let (id, _) = sign_in_saving(&mut bezel, "typed");
    wait_until(&mut bezel, |b| snapshot(b).credentials.len() == 2);
    block_saves(&_alive);
    bezel.on_engine(engine(&bezel, id), connected());
    wait_until(&mut bezel, |b| b.session(id).unwrap().notice.is_some());
    assert!(bezel.notice.is_none(), "not the Main window's notice");
}

#[test]
fn a_quit_question_closes_the_palette_over_it() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    live_tab(&mut bezel, "n_dc01", None, 701);
    bezel.here.palette.open = true;
    let mut rt = Runtime::new(bezel, crate::view::view, (800.0, 600.0), Env::new(false, 1.0));
    rt.update(|s, tx| {
        let _ = crate::windows::on_quit_request(s, tx);
    });
    assert!(rt.state.quitting && !rt.state.here.palette.open);
}

fn physical(key: rune::PhysicalKeyCode, mods: Mods) -> PhysicalInput {
    PhysicalInput::Key {
        key,
        mods,
        pressed: true,
        repeat: false,
        text: None,
        consumed_mods: Mods::default(),
    }
}

#[test]
fn a_command_chord_held_across_a_tab_switch_still_switches_tabs() {
    use rune::PhysicalKeyCode as K;
    let Fixture { mut bezel, _alive, .. } = fixture();
    let tabs: Vec<SessionId> = (0..4).map(|i| live_tab(&mut bezel, "n_dc01", None, 701 + i)).collect();
    bezel.reveal(tabs[0]);
    let mut rt = Runtime::new(bezel, crate::view::view, (800.0, 600.0), Env::new(false, 1.0));
    let command = Mods {
        cmd: true,
        logo: true,
        ..Mods::default()
    };
    let shift_command = Mods { shift: true, ..command };
    let press = |rt: &mut Runtime<Bezel>, key: K, mods: Mods| {
        let id = rt.state.active.expect("a current Tab");
        let mut taken = false;
        rt.update(|s, tx| taken = s.physical(id, &physical(key, mods), tx));
        assert!(taken);
    };
    // ⌘2 then, with ⌘ still down in the new Tab, 3. A modifier key's own event carries the
    // modifiers from before it, as winit on macOS delivers it.
    press(&mut rt, K::SuperLeft, Mods::default());
    press(&mut rt, K::Digit2, command);
    assert_eq!(rt.state.active, Some(tabs[1]));
    press(&mut rt, K::Digit3, command);
    assert_eq!(rt.state.active, Some(tabs[2]), "⌘3, not a 3 typed into Tab 2");
    // ⇧⌘] twice without letting go.
    press(&mut rt, K::ShiftLeft, command);
    press(&mut rt, K::BracketRight, shift_command);
    assert_eq!(rt.state.active, Some(tabs[3]));
    press(&mut rt, K::BracketRight, shift_command);
    assert_eq!(rt.state.active, Some(tabs[0]));
    for id in &tabs[1..] {
        assert!(
            !holds_keys(&mut rt.state, *id),
            "every Tab left lets go of what it held"
        );
    }
}

#[test]
fn a_refused_assignment_after_the_session_ended_is_still_reported_on_it() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let (id, _) = sign_in_saving(&mut bezel, "typed");
    wait_until(&mut bezel, |b| snapshot(b).credentials.len() == 2);
    block_saves(&_alive);
    let engine = engine(&bezel, id);
    bezel.on_engine(engine, connected());
    bezel.on_engine(
        engine,
        Event::State(State::Disconnected(Ended {
            message: "lab dropped".into(),
            details: String::new(),
            by_user: false,
        })),
    );
    assert!(matches!(screen(&bezel, id), Screen::Ended(_)));
    wait_until(&mut bezel, |b| b.session(id).unwrap().notice.is_some());
    assert!(bezel.notice.is_none());
}

#[test]
fn the_palette_lists_only_sessions_still_open() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let ended = live_tab(&mut bezel, "n_dc01", None, 701);
    bezel.on_engine(
        701,
        Event::State(State::Disconnected(Ended {
            message: "dc01 dropped".into(),
            details: String::new(),
            by_user: false,
        })),
    );
    let live = live_tab(&mut bezel, "n_dc02", None, 702);
    let rows = crate::palette::rows("dc", &bezel.sessions, bezel.library.ready());
    let open: Vec<_> = rows
        .iter()
        .filter_map(|r| match r.item {
            crate::palette::Item::Open(id) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(open, vec![live]);
    // Return on dc01's Saved row starts the ended Tab again.
    let index = rows
        .iter()
        .position(|r| r.item == crate::palette::Item::Saved("n_dc01".into()))
        .unwrap();
    bezel.here.palette.query = TextEdit::new("dc");
    bezel.choose(index, crate::palette::How::Return);
    assert_eq!(bezel.active, Some(ended));
    assert!(!matches!(screen(&bezel, ended), Screen::Ended(_)));
}

/// The clipboard text the live Session's Windows has, as Bezel knows it.
fn offered(bezel: &Bezel, id: SessionId) -> Option<&str> {
    match screen(bezel, id) {
        Screen::Live(live) => live.offered.as_deref(),
        _ => panic!("not live"),
    }
}

#[test]
fn text_copied_in_one_session_reaches_the_mac_and_every_other_session() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = live_tab(&mut bezel, "n_dc01", None, 701);
    let dc02 = live_tab(&mut bezel, "n_dc02", None, 702);
    bezel.mac_copied(Some("copied on the Mac".into()));
    assert_eq!(offered(&bezel, dc01), Some("copied on the Mac"));
    assert_eq!(offered(&bezel, dc02), Some("copied on the Mac"));
    // dc01's Windows copies: its text is for the Mac, and dc01 has it already.
    bezel.on_engine(701, Event::Clipboard(Some("copied in dc01".into())));
    assert_eq!(bezel.to_mac.as_deref(), Some("copied in dc01"));
    assert_eq!(offered(&bezel, dc01), Some("copied in dc01"));
    bezel.mac_copied(Some("copied in dc01".into()));
    assert_eq!(offered(&bezel, dc02), Some("copied in dc01"), "pasted in dc02");
    // Something other than text copied in dc02 leaves the Mac alone, and dc02 is offered the
    // Mac's text again the next time it changes.
    bezel.to_mac = None;
    bezel.on_engine(702, Event::Clipboard(None));
    assert_eq!(bezel.to_mac, None);
    assert_eq!(offered(&bezel, dc02), None);
    bezel.mac_copied(Some("copied in dc01".into()));
    assert_eq!(offered(&bezel, dc02), Some("copied in dc01"));
    // No text on the Mac (an image, say) is offered as nothing.
    bezel.mac_copied(None);
    assert_eq!((offered(&bezel, dc01), offered(&bezel, dc02)), (None, None));
}

/// A read of the Mac's clipboard started before a Session copied finds the text the copy
/// replaces; offering that back would undo the copy in the Session that made it.
#[test]
fn a_mac_read_from_before_a_windows_copy_offers_nothing() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = live_tab(&mut bezel, "n_dc01", None, 701);
    let read = bezel.request();
    bezel.pasteboard.reading = Some(read);
    bezel.on_engine(701, Event::Clipboard(Some("copied in dc01".into())));
    // The poll queues the copy for the Mac. Rune hasn't written it yet, so the change count is
    // still the one from before it, and no read starts on it.
    bezel.share_clipboard(&mut rune::Tx::default());
    assert!(bezel.pasteboard.reading.is_none());
    bezel
        .outbox
        .send(Message::MacText(read, Some("copied on the Mac before".into())))
        .unwrap();
    bezel.drain();
    assert_eq!(offered(&bezel, dc01), Some("copied in dc01"));
}

#[test]
fn a_session_that_ended_reconnects_as_it_signed_in_and_stays_muted() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let dc01 = live_tab(&mut bezel, "n_dc01", Some("c_admin"), 701);
    bezel.toggle_mute(dc01);
    bezel.on_engine(701, connected());
    bezel.on_engine(701, Event::State(State::Reconnecting));
    assert!(matches!(screen(&bezel, dc01), Screen::Live(l) if l.state == Phase::Reconnecting));
    assert_eq!(bezel.session(dc01).unwrap().dot(), Some(Dot::Connecting), "amber");
    bezel.on_engine(
        701,
        Event::State(State::Disconnected(Ended {
            message: "The connection to dc01 was lost and did not come back".into(),
            details: String::new(),
            by_user: false,
        })),
    );
    assert!(matches!(screen(&bezel, dc01), Screen::Ended(_)));
    bezel.reconnect(dc01);
    wait_until(&mut bezel, |b| matches!(screen(b, dc01), Screen::Live(_)));
    assert!(bezel.session(dc01).unwrap().muted);
    bezel.toggle_mute(dc01);
    assert!(!bezel.session(dc01).unwrap().muted);
    // A New host asks again: Bezel kept no password for it.
    let host = bezel.open_host(Address::parse("10.0.0.5").unwrap(), Opening::Tab);
    *screen_mut(&mut bezel, host) = Screen::Ended(Ended {
        message: "10.0.0.5 ended the session".into(),
        details: String::new(),
        by_user: false,
    });
    bezel.reconnect(host);
    assert!(matches!(screen(&bezel, host), Screen::SignIn(_)));
}

#[test]
fn settings_replaces_the_desktop_and_returns_to_live_tabs_without_closing_them() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let first = live_tab(&mut bezel, "n_dc01", None, 701);
    let second = live_tab(&mut bezel, "n_dc02", None, 702);
    bezel.on_engine(701, connected());
    bezel.on_engine(702, connected());
    let mut rt = Runtime::new(bezel, crate::view::view, (900.0, 600.0), Env::new(false, 1.0));
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    hold_shift(&mut rt.state, second);
    shortcut(&mut rt, command(','));
    assert!(!holds_keys(&mut rt.state, second));
    assert!(rt.find("settings-page").is_some() && rt.state.sheet.is_none());
    assert!(rt.find("tab-actions").is_none() && rt.find("area").is_none());
    assert_eq!(rt.state.current(), None);
    shortcut(&mut rt, command('w'));
    assert_eq!(rt.state.current(), Some(second));
    assert!(rt.find(&crate::view::desktop_key(second)).is_some());
    press(&mut rt, "sidebar-settings");
    press(&mut rt, &format!("t-{first}"));
    assert_eq!(rt.state.current(), Some(first));
    shortcut(&mut rt, command(','));
    shortcut(
        &mut rt,
        KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        },
    );
    assert_eq!(rt.state.current(), Some(first));
    rt.physical_input(physical(rune::PhysicalKeyCode::Digit2, command('2').mods));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.current(), Some(second), "the desktop has keyboard focus again");
    assert_eq!(rt.state.tabs().map(|s| s.id).collect::<Vec<_>>(), [first, second]);
    assert_eq!((engine(&rt.state, first), engine(&rt.state, second)), (701, 702));
}

#[test]
fn settings_can_open_the_palette_with_no_tabs_and_returns_to_the_connect_box() {
    let Fixture { bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(bezel, crate::view::view, (640.0, 420.0), Env::new(true, 1.0));
    rt.frame(0.0);
    shortcut(&mut rt, command(','));
    shortcut(&mut rt, command('k'));
    assert!(rt.find("palette").is_some() && rt.find("connect-box").is_none());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.settings.open && !rt.state.here.palette.open);
    press(&mut rt, "settings-back");
    typed(&mut rt, "localhost");
    assert_eq!(rt.state.here.palette.query.text, "localhost");
}

#[test]
fn settings_changes_show_at_once_persist_and_reach_live_sessions() {
    let Fixture { bezel, _alive, .. } = fixture();
    let mut rt = Runtime::new(bezel, crate::view::view, (1024.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let dc01 = live_tab(&mut rt.state, "n_dc01", None, 701);
    shortcut(&mut rt, command(','));
    assert!(rt.find("settings-appearance").is_some(), "⌘, opens Settings");
    rt.state.set_setting(Setting::Appearance(Appearance::Dark));
    rt.state.set_setting(Setting::CommandKey(CommandKey::WindowsKey));
    rt.state.close_settings();
    rt.state.open_settings();
    let shown = rt.state.settings.shown(snapshot(&rt.state).settings);
    assert_eq!(
        (shown.appearance, shown.command_key),
        (Appearance::Dark, CommandKey::WindowsKey),
        "both show while they save"
    );
    wait_until(&mut rt.state, |b| {
        b.library.ready().unwrap().settings.command_key == CommandKey::WindowsKey
    });
    assert!(rt.state.dark(false));
    assert!(
        matches!(screen(&rt.state, dc01), Screen::Live(l) if l.keyboard.command_key() == CommandKey::WindowsKey),
        "the live Session's ⌘ is the Windows key from now on"
    );
    let saved = Store_::open(library_file(&_alive), MemorySecrets::default())
        .unwrap()
        .snapshot()
        .settings;
    assert_eq!(
        (saved.appearance, saved.command_key, saved.remember_certificates),
        (Appearance::Dark, CommandKey::WindowsKey, false)
    );
    // A refused change goes back to what is on disk, and says so.
    block_saves(&_alive);
    rt.state.set_setting(Setting::RememberCertificates(true));
    wait_until(&mut rt.state, |b| b.settings.error.is_some());
    assert!(
        !rt.state
            .settings
            .shown(snapshot(&rt.state).settings)
            .remember_certificates
    );
}

#[test]
fn command_comma_on_the_desktop_opens_settings_and_command_q_taps_no_windows_key() {
    use rune::PhysicalKeyCode as K;
    let Fixture { mut bezel, _alive, .. } = fixture();
    let id = live_tab(&mut bezel, "n_dc01", None, 701);
    let mut rt = Runtime::new(bezel, crate::view::view, (800.0, 600.0), Env::new(false, 1.0));
    let command = Mods {
        cmd: true,
        logo: true,
        ..Mods::default()
    };
    let mut taken = false;
    rt.update(|s, tx| taken = s.physical(id, &physical(K::SuperLeft, Mods::default()), tx));
    rt.update(|s, tx| taken &= s.physical(id, &physical(K::Comma, command), tx));
    assert!(taken && rt.state.settings.open);
    rt.state.close_settings();
    // ⌘ let go, then down again for ⌘Q, whose Q the app menu takes before the desktop.
    let Screen::Live(live) = screen_mut(&mut rt.state, id) else {
        panic!()
    };
    live.keyboard.key(Scancode::WINDOWS_LEFT, false);
    live.keyboard.key(Scancode::WINDOWS_LEFT, true);
    rt.update(|s, tx| {
        crate::windows::on_quit_request(s, tx);
    });
    let Screen::Live(live) = screen_mut(&mut rt.state, id) else {
        panic!()
    };
    assert_eq!(
        live.keyboard.key(Scancode::WINDOWS_LEFT, false),
        KeyOutcome::Send(Vec::new()),
        "⌘'s key-up after the question is no lone Windows key tap"
    );
}

#[test]
fn keys_held_while_reconnecting_are_pressed_again_once_connected() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let id = live_tab(&mut bezel, "n_dc01", None, 701);
    bezel.on_engine(701, connected());
    hold_shift(&mut bezel, id);
    bezel.on_engine(
        701,
        Event::State(State::Connected {
            width: 1024,
            height: 640,
        }),
    );
    assert!(holds_keys(&mut bezel, id), "a new size keeps the keys held");
    bezel.on_engine(701, Event::State(State::Reconnecting));
    // Shift went down during the outage, when the engine sent nothing.
    hold_shift(&mut bezel, id);
    bezel.on_engine(701, connected());
    assert!(
        !holds_keys(&mut bezel, id),
        "the keyboard starts over, so the next key presses Shift for the new connection"
    );
}

#[test]
fn open_data_folder_makes_the_folder_first_and_says_when_it_cannot() {
    let Fixture { mut bezel, _alive, .. } = fixture();
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("Application Support").join("Bezel");
    bezel.open_folder(folder.clone());
    wait_until(&mut bezel, |b| b.data_folder.is_some());
    assert!(folder.is_dir(), "made before Finder is asked to show it");
    bezel.data_folder = None;
    // Under a file, no folder can be made.
    let file = home.path().join("file");
    std::fs::write(&file, "").unwrap();
    bezel.open_settings();
    bezel.open_folder(file.join("Bezel"));
    wait_until(&mut bezel, |b| b.settings.error.is_some());
    assert!(bezel.data_folder.is_none());
}
