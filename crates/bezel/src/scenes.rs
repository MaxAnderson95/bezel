//! Named states for headless renders (`bezel --snap out.png --scene sign-in`). Each brings its
//! own Library, so a render never shows the person's data.

use bezel_core::address::Address;
use bezel_core::library::{Connection, Credential, Group, SidebarMode, SidebarSort, Snapshot};
use bezel_core::trust::{Certificate, Fingerprint, Question, TrustedCertificate};
use bezel_rdp::{CertificateRequest, Ended};
use rune::TextEdit;
use time::macros::date;

use crate::app::{
    Bezel, Destination, Library, Opening, Phase, Screen, Session, fixture_retry, fixture_session, fixture_sign_in,
    today,
};
use crate::manage::Delete;
use crate::updater::Updates;
use crate::windows::Window;

type Scene = (&'static str, fn(&mut Bezel));

pub const SCENES: &[Scene] = &[
    ("error", |s| {
        s.library = Library::Ready(library());
        let ended = Ended {
            message: "dc01.corp.lan refused the connection on port 3389".into(),
            details: "connection refused".into(),
            by_user: false,
        };
        tab(
            s,
            session(1, Destination::new_host(address("dc01.corp.lan")), Screen::Ended(ended)),
        );
    }),
    ("lost", |s| {
        s.library = Library::Ready(library());
        let ended = Ended {
            message: "The connection to dc01.corp.lan was lost and did not come back".into(),
            details: "connection reset by peer".into(),
            by_user: false,
        };
        tab(s, session(1, Destination::connection(&dc01()), Screen::Ended(ended)));
    }),
    ("first-run", |s| s.library = Library::Ready(Snapshot::default())),
    ("library-error", |s| {
        s.library = Library::Failed(
            "~/Library/Application Support/Bezel/bezel.toml has an error on line 12: invalid type: string \"rdp\", expected u16".into(),
        )
    }),
    ("connect-box", |s| {
        s.library = Library::Ready(library());
        s.here.palette.query = TextEdit::new("dc");
    }),
    ("sidebar", |s| {
        s.library = Library::Ready(library());
        tab(s, connected(1, &dc01()));
    }),
    ("sidebar-custom", |s| {
        let mut snapshot = library();
        snapshot.settings.sidebar_sort = SidebarSort::Custom;
        snapshot.connections.reverse();
        s.library = Library::Ready(snapshot);
        tab(s, connected(1, &dc01()));
    }),
    ("sidebar-peek", |s| {
        let mut snapshot = library();
        snapshot.settings.sidebar = SidebarMode::AutoHidden;
        s.library = Library::Ready(snapshot);
        tabs(s);
        s.list.peek = true;
    }),
    ("tabs", |s| {
        s.library = Library::Ready(library());
        tabs(s);
    }),
    ("many-tabs", |s| {
        let mut snapshot = library();
        for id in 1..=14 {
            let mut c = dc01();
            c.id = format!("n_build{id}").as_str().into();
            c.name = format!("Build worker {id:02} · North America");
            c.host = format!("build-{id:02}.north-america.example.test");
            tab(s, connected(id, &c));
            snapshot.connections.push(c);
        }
        s.library = Library::Ready(snapshot);
    }),
    ("connections", |s| {
        let mut snapshot = library();
        snapshot.settings.sidebar = SidebarMode::AutoHidden;
        s.library = Library::Ready(snapshot);
        tabs(s);
        s.browse_connections();
    }),
    ("filtered", |s| {
        s.library = Library::Ready(library());
        tabs(s);
        s.list.filter = TextEdit::new("infra");
        s.list.filter.focused = true;
    }),
    ("auto-hidden", |s| {
        let mut snapshot = library();
        snapshot.settings.sidebar = SidebarMode::AutoHidden;
        s.library = Library::Ready(snapshot);
        tabs(s);
    }),
    ("session-window-live", |s| {
        s.library = Library::Ready(library());
        tab(s, connected(1, &dc01()));
        s.move_to_window(1, None);
        s.here.window = Window::Session(1);
    }),
    ("palette", |s| {
        s.library = Library::Ready(library());
        tabs(s);
        s.here.palette.open = true;
        s.here.palette.query = TextEdit::new("dc");
        s.here.palette.selected = 1;
    }),
    ("palette-manage", |s| {
        s.library = Library::Ready(library());
        tabs(s);
        s.here.palette.open = true;
        s.here.palette.query = TextEdit::new("set");
    }),
    ("palette-new-host", |s| {
        s.library = Library::Ready(library());
        tabs(s);
        s.here.palette.open = true;
        s.here.palette.query = TextEdit::new("10.0.0.5:3390");
    }),
    ("session-window", |s| {
        s.library = Library::Ready(library());
        tabs(s);
        s.open_window(2, None);
        s.here.window = Window::Session(2);
    }),
    ("session-window-sign-in", |s| {
        s.library = Library::Ready(library());
        let id = s.open_host(address("10.0.0.5"), Opening::Window);
        s.here.window = Window::Session(id);
    }),
    ("quit", |s| {
        s.library = Library::Ready(library());
        tabs(s);
        s.quitting = true;
    }),
    ("sign-in", |s| {
        s.library = Library::Ready(library());
        s.open(&"n_lab".into(), Opening::Tab, false);
        if let Some(Screen::SignIn(sign_in)) = s.sessions.last_mut().map(|x| &mut x.screen) {
            sign_in.username = TextEdit::new(r"CORP\admin.max");
            sign_in.password = TextEdit::new("hunter2").secure();
            sign_in.error = Some("The username or password is incorrect".into());
        }
    }),
    ("sign-in-save", |s| {
        s.library = Library::Ready(library());
        let id = s.open_host(address("10.0.0.5"), Opening::Tab);
        if let Some(Screen::SignIn(sign_in)) = s.sessions.last_mut().map(|x| &mut x.screen) {
            sign_in.username = TextEdit::new("administrator");
            sign_in.password = TextEdit::new("hunter2").secure();
        }
        s.toggle_save_credential(id);
    }),
    ("sign-in-saved", |s| {
        s.library = Library::Ready(library());
        s.open(&"n_lab".into(), Opening::Tab, false);
        if let Some(id) = s.active {
            s.sign_in_with(id, Some("c_admin".into()));
        }
    }),
    ("retry", |s| {
        s.library = Library::Ready(library());
        let admin = library().credentials[0].clone();
        tab(s, session(1, Destination::connection(&dc01()), fixture_retry(admin)));
    }),
    ("connecting", |s| {
        s.library = Library::Ready(library());
        tab(
            s,
            fixture_session(1, Destination::new_host(fs01()), Phase::Connecting, None),
        );
    }),
    ("certificate", |s| {
        s.library = Library::Ready(library());
        let request = CertificateRequest::detached("fs01.corp.lan", 3389, Question::FirstUse(certificate()));
        tab(
            s,
            fixture_session(1, Destination::new_host(fs01()), Phase::Connecting, Some(request)),
        );
    }),
    ("certificate-changed", |s| {
        s.library = Library::Ready(library());
        let question = Question::Changed {
            trusted: trusted(),
            presented: certificate(),
        };
        let request = CertificateRequest::detached("fs01.corp.lan", 3389, question);
        tab(
            s,
            fixture_session(1, Destination::new_host(fs01()), Phase::Connecting, Some(request)),
        );
    }),
    ("new-connection", |s| {
        s.library = Library::Ready(library());
        s.new_connection(Some("g_infra".into()));
        if let Some(crate::manage::Sheet::Connection(form)) = &mut s.sheet {
            form.host = TextEdit::new("dc03.corp.lan");
            form.credential = Some("c_admin".into());
        }
    }),
    ("edit-connection", |s| {
        s.library = Library::Ready(library());
        s.edit_connection(&"n_dc01".into());
    }),
    ("new-group", |s| {
        s.library = Library::Ready(library());
        s.new_group();
    }),
    ("credentials", |s| {
        s.library = Library::Ready(library());
        s.open_credentials(None);
    }),
    ("credentials-empty", |s| {
        s.library = Library::Ready(Snapshot::default());
        s.open_credentials(None);
    }),
    ("certificates-empty", |s| {
        s.library = Library::Ready(Snapshot::default());
        s.open_certificates();
    }),
    ("new-credential", |s| {
        s.library = Library::Ready(library());
        s.open_credentials(None);
        s.new_credential();
    }),
    ("delete-credential", |s| {
        s.library = Library::Ready(library());
        s.open_credentials(None);
        s.ask_delete(Delete::Credential("c_admin".into()));
    }),
    ("delete-group", |s| {
        s.library = Library::Ready(library());
        s.ask_delete(Delete::Group("g_infra".into()));
    }),
    ("certificate-confirm", |s| {
        s.library = Library::Ready(library());
        let question = Question::Changed {
            trusted: trusted(),
            presented: certificate(),
        };
        let request = CertificateRequest::detached("fs01.corp.lan", 3389, question);
        let mut session = fixture_session(1, Destination::new_host(fs01()), Phase::Connecting, Some(request));
        if let Screen::Live(live) = &mut session.screen
            && let Some(prompt) = &mut live.certificate
        {
            prompt.confirming = true;
        }
        tab(s, session);
    }),
    ("reconnecting", |s| {
        s.library = Library::Ready(library());
        let mut session = connected(1, &dc01());
        if let Screen::Live(live) = &mut session.screen {
            live.state = Phase::Reconnecting;
        }
        tab(s, session);
    }),
    ("notice", |s| {
        s.library = Library::Ready(library());
        tab(s, connected(1, &dc01()));
        s.notice = Some("Bezel couldn't save that change. The disk is full.".into());
    }),
    ("certificates", |s| {
        s.library = Library::Ready(certificates());
        s.open_certificates();
        s.toggle_certificate("fs01.corp.lan", 3389);
    }),
    ("certificates-search", |s| {
        s.library = Library::Ready(certificates());
        s.open_certificates();
        if let Some(crate::manage::Sheet::Certificates(sheet)) = &mut s.sheet {
            sheet.search = TextEdit::new("web");
            sheet.search.focused = true;
        }
    }),
    ("certificates-clear", |s| {
        s.library = Library::Ready(certificates());
        s.open_certificates();
        s.ask_delete(Delete::Certificates);
    }),
    ("settings", |s| {
        s.library = Library::Ready(library());
        tab(s, connected(1, &dc01()));
        s.updates = Some(updates(None));
        s.open_settings();
    }),
    ("update-reminder", |s| {
        s.library = Library::Ready(library());
        tab(s, connected(1, &dc01()));
        s.updates = Some(updates(Some("1.1.0")));
    }),
];

/// Sparkle's state as Bezel.app sees it, with a fixed version so a release changes no golden.
fn updates(pending: Option<&str>) -> Updates {
    Updates {
        version: "1.0.0".into(),
        can_check: true,
        checks_automatically: true,
        installs_automatically: false,
        pending: pending.map(str::to_owned),
    }
}

fn session(id: u64, to: Destination, screen: Screen) -> Session {
    let mut session = fixture_session(id, to, Phase::Connecting, None);
    session.screen = screen;
    session
}

/// Connected, showing a desktop.
fn connected(id: u64, connection: &Connection) -> Session {
    let session = fixture_session(
        id,
        Destination::connection(connection),
        Phase::Connected {
            width: 2048,
            height: 1280,
        },
        None,
    );
    if let Some(live) = session.live() {
        let (width, height) = (256, 160);
        live.handle
            .framebuffer()
            .set(width, height, desktop_rgba(width, height));
    }
    session
}

/// What a server might send: a blue wallpaper over a dark taskbar. It stands in for remote
/// pixels, which no kit token describes.
fn desktop_rgba(width: u32, height: u32) -> Vec<u8> {
    let taskbar = height - height / 16;
    (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                if y >= taskbar {
                    [32, 32, 40, 255]
                } else {
                    let t = (x + y) * 255 / (width + taskbar);
                    [16, (64 + t / 3) as u8, (140 + t / 3) as u8, 255]
                }
            })
        })
        .collect()
}

/// Adds the Session as a Tab and makes it the current one.
fn tab(s: &mut Bezel, session: Session) {
    s.active = Some(session.id);
    s.sessions.push(session);
}

/// dc01 connected and current, dc02 connecting, fs01 asking for a password, a New host that
/// ended.
fn tabs(s: &mut Bezel) {
    let library = library();
    let connection = |id: &str| library.connection(&id.into()).cloned().expect("a fixture connection");
    let ended = Ended {
        message: "10.0.0.9 refused the connection on port 3389".into(),
        details: "connection refused".into(),
        by_user: false,
    };
    s.sessions = vec![
        connected(1, &dc01()),
        fixture_session(
            2,
            Destination::connection(&connection("n_dc02")),
            Phase::Connecting,
            None,
        ),
        session(3, Destination::connection(&connection("n_fs01")), fixture_sign_in()),
        session(4, Destination::new_host(address("10.0.0.9")), Screen::Ended(ended)),
    ];
    s.active = Some(1);
}

fn address(host: &str) -> Address {
    Address::parse(host).expect("a fixture address")
}

fn fs01() -> Address {
    address("fs01.corp.lan")
}

fn dc01() -> Connection {
    Connection {
        id: "n_dc01".into(),
        name: "dc01".into(),
        host: "dc01.corp.lan".into(),
        port: 3389,
        credential: Some("c_admin".into()),
        group: Some("g_infra".into()),
    }
}

fn library() -> Snapshot {
    let connection = |id: &str, name: &str, credential: Option<&str>, group: Option<&str>| Connection {
        id: id.into(),
        name: name.into(),
        host: format!("{name}.corp.lan"),
        port: 3389,
        credential: credential.map(Into::into),
        group: group.map(Into::into),
    };
    Snapshot {
        groups: vec![
            Group {
                id: "g_infra".into(),
                name: "Infrastructure".into(),
            },
            Group {
                id: "g_files".into(),
                name: "File servers".into(),
            },
        ],
        credentials: vec![
            Credential {
                id: "c_admin".into(),
                name: "Domain admin".into(),
                username: r"CORP\admin.max".into(),
                // Relative to today, as the Credentials window counts the days to it.
                password_updated: Some(today() - time::Duration::days(95)),
            },
            Credential {
                id: "c_local".into(),
                name: "Local administrator".into(),
                username: "administrator".into(),
                password_updated: None,
            },
        ],
        connections: vec![
            dc01(),
            connection("n_dc02", "dc02", Some("c_admin"), Some("g_infra")),
            connection("n_ca01", "ca01", Some("c_admin"), Some("g_infra")),
            connection("n_fs01", "fs01", Some("c_admin"), Some("g_files")),
            connection("n_fs02", "fs02", Some("c_local"), Some("g_files")),
            connection("n_lab", "lab-win11", None, None),
        ],
        trusted_certificates: vec![trusted()],
        ..Snapshot::default()
    }
}

/// The fixture Library with a Trusted certificate for each of twelve hosts, more than the
/// Certificates dialog shows at once.
fn certificates() -> Snapshot {
    let mut snapshot = library();
    let hosts = [
        ("dc01.corp.lan", "CORP Issuing CA 01"),
        ("dc02.corp.lan", "CORP Issuing CA 01"),
        ("ca01.corp.lan", "CORP Root CA"),
        ("fs02.corp.lan", "CORP Issuing CA 01"),
        ("web01.corp.lan", "CORP Issuing CA 02"),
        ("web02.corp.lan", "CORP Issuing CA 02"),
        ("sql01.corp.lan", "CORP Issuing CA 02"),
        ("jump.corp.example", "CORP Issuing CA 01"),
        ("lab-win11", "lab-win11"),
        ("10.0.0.5", "10.0.0.5"),
        ("build-01.north-america.example.test", "CORP Issuing CA 02"),
    ];
    for (index, (host, issuer)) in hosts.into_iter().enumerate() {
        let certificate = Certificate {
            sha256: Fingerprint::of(host.as_bytes()),
            subject: host.into(),
            issuer: issuer.into(),
            self_signed: host == issuer,
            not_before: date!(2026 - 03 - 14),
            not_after: date!(2027 - 06 - 30) + time::Duration::days(index as i64 * 9),
        };
        snapshot.trusted_certificates.push(TrustedCertificate::new(
            host,
            3389,
            &certificate,
            date!(2026 - 10 - 03) + time::Duration::days(index as i64 * 5),
        ));
    }
    snapshot
}

fn trusted() -> TrustedCertificate {
    TrustedCertificate {
        sha256: "7F3A91C20D5E88B41A6CE34792FD057BC8219E44A06DF1385B72CE0913B68AE5"
            .parse()
            .expect("a fingerprint"),
        ..TrustedCertificate::new("fs01.corp.lan", 3389, &certificate(), date!(2026 - 10 - 03))
    }
}

fn certificate() -> Certificate {
    Certificate {
        sha256: Fingerprint::of(b"fs01"),
        subject: "fs01.corp.lan".into(),
        issuer: "fs01.corp.lan".into(),
        self_signed: true,
        not_before: date!(2026 - 03 - 14),
        not_after: date!(2027 - 03 - 14),
    }
}
