//! Bezel.app updates itself with Sparkle's standard updater, which reads `SUFeedURL` and
//! `SUPublicEDKey` from the app's Info.plist (`scripts/bundle.sh`).
//!
//! A scheduled update Sparkle would open behind other windows, or over a Session that holds the
//! keyboard, waits instead as `Updates::pending`, which the Main window shows as a reminder.
//! Sparkle shows its alert itself only when it can take focus and no Session is live, so a
//! keystroke meant for Windows never lands on an update prompt.

use crate::windows::Alarm;

/// What Settings and the Main window show of updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Updates {
    /// The installed version, the app's `CFBundleShortVersionString`.
    pub version: String,
    pub can_check: bool,
    pub checks_automatically: bool,
    /// Download updates in the background and install them when Bezel quits.
    pub installs_automatically: bool,
    /// The version of a scheduled update nobody has looked at yet.
    pub pending: Option<String>,
}

#[derive(Default)]
pub struct Updater(State);

#[derive(Default)]
enum State {
    #[default]
    Unstarted,
    /// Windows, a build run outside Bezel.app, a headless render or a test.
    Off,
    #[cfg(target_os = "macos")]
    Running(sparkle::Sparkle),
}

impl Updater {
    /// Starts Sparkle the first time, then returns what it currently says, or `None` while Bezel
    /// doesn't update itself. `busy` is true while a Session is live, so a scheduled update
    /// stays a reminder rather than an alert.
    pub fn poll(&mut self, alarm: &Alarm, busy: bool) -> Option<Updates> {
        if matches!(self.0, State::Unstarted) {
            self.0 = start(alarm);
        }
        #[cfg(target_os = "macos")]
        if let State::Running(sparkle) = &self.0 {
            return Some(sparkle.updates(busy));
        }
        let _ = busy;
        None
    }

    /// Looks for an update now, or brings forward the one Sparkle is already showing or holding
    /// as a reminder.
    pub fn check_now(&self) {
        #[cfg(target_os = "macos")]
        if let State::Running(sparkle) = &self.0 {
            sparkle.check_now();
        }
    }

    pub fn set_checks_automatically(&self, on: bool) {
        #[cfg(target_os = "macos")]
        if let State::Running(sparkle) = &self.0 {
            sparkle.set_checks_automatically(on);
        }
        let _ = on;
    }

    pub fn set_installs_automatically(&self, on: bool) {
        #[cfg(target_os = "macos")]
        if let State::Running(sparkle) = &self.0 {
            sparkle.set_installs_automatically(on);
        }
        let _ = on;
    }
}

#[cfg(target_os = "macos")]
fn start(alarm: &Alarm) -> State {
    if rune::is_headless() {
        return State::Off;
    }
    sparkle::Sparkle::start(alarm).map_or(State::Off, State::Running)
}

#[cfg(not(target_os = "macos"))]
fn start(_: &Alarm) -> State {
    State::Off
}

/// `SPUStandardUpdaterController` through the Objective-C runtime. `build.rs` links
/// Sparkle.framework, so its classes are registered by the time Bezel runs.
#[cfg(target_os = "macos")]
mod sparkle {
    use std::cell::{Cell, RefCell};

    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_foundation::{NSBundle, NSString, ns_string};

    use super::Updates;
    use crate::windows::Alarm;

    pub struct Sparkle {
        controller: Retained<AnyObject>,
        updater: Retained<AnyObject>,
        /// Sparkle holds its user driver's delegate weakly.
        delegate: Retained<Delegate>,
        version: String,
    }

    impl Sparkle {
        /// `None` outside an app bundle that names a feed, as for `cargo run` and the tests,
        /// where Sparkle would only report that it can't start.
        pub fn start(alarm: &Alarm) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let bundle = NSBundle::mainBundle();
            bundle.objectForInfoDictionaryKey(ns_string!("SUFeedURL"))?;
            let version = bundle
                .objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))
                .and_then(|v| v.downcast::<NSString>().ok())
                .map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |v| v.to_string());
            let Some(class) = AnyClass::get(c"SPUStandardUpdaterController") else {
                tracing::warn!("Sparkle.framework isn't loaded, so Bezel won't update itself");
                return None;
            };
            let delegate = Delegate::new(mtm, alarm.clone());
            // SAFETY: the initializer and property match Sparkle 2's SPUStandardUpdaterController.
            let (controller, updater) = unsafe {
                let allocated: Allocated<AnyObject> = msg_send![class, alloc];
                let controller: Retained<AnyObject> = msg_send![
                    allocated,
                    initWithStartingUpdater: true,
                    updaterDelegate: None::<&AnyObject>,
                    userDriverDelegate: &*delegate
                ];
                let updater: Retained<AnyObject> = msg_send![&controller, updater];
                (controller, updater)
            };
            Some(Self {
                controller,
                updater,
                delegate,
                version,
            })
        }

        pub fn updates(&self, busy: bool) -> Updates {
            let shared = self.delegate.ivars();
            shared.busy.set(busy);
            // SAFETY: SPUUpdater's BOOL properties.
            unsafe {
                Updates {
                    version: self.version.clone(),
                    can_check: msg_send![&self.updater, canCheckForUpdates],
                    checks_automatically: msg_send![&self.updater, automaticallyChecksForUpdates],
                    installs_automatically: msg_send![&self.updater, automaticallyDownloadsUpdates],
                    pending: shared.pending.borrow().clone(),
                }
            }
        }

        pub fn check_now(&self) {
            // SAFETY: SPUStandardUpdaterController's action, which takes any sender.
            let () = unsafe { msg_send![&self.controller, checkForUpdates: None::<&AnyObject>] };
        }

        pub fn set_checks_automatically(&self, on: bool) {
            // SAFETY: SPUUpdater's BOOL property.
            let () = unsafe { msg_send![&self.updater, setAutomaticallyChecksForUpdates: on] };
        }

        pub fn set_installs_automatically(&self, on: bool) {
            // SAFETY: SPUUpdater's BOOL property.
            let () = unsafe { msg_send![&self.updater, setAutomaticallyDownloadsUpdates: on] };
        }
    }

    pub struct Shared {
        pending: RefCell<Option<String>>,
        busy: Cell<bool>,
        alarm: Alarm,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and Delegate doesn't implement Drop.
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[name = "BezelUpdaterDelegate"]
        #[ivars = Shared]
        struct Delegate;

        // SAFETY: NSObjectProtocol has no safety requirements.
        unsafe impl NSObjectProtocol for Delegate {}

        // SPUStandardUserDriverDelegate's optional methods, which Sparkle looks up with
        // respondsToSelector:. SAFETY: each signature matches SPUStandardUserDriverDelegate.h.
        impl Delegate {
            #[unsafe(method(supportsGentleScheduledUpdateReminders))]
            fn supports_gentle_reminders(&self) -> bool {
                true
            }

            #[unsafe(method(standardUserDriverShouldHandleShowingScheduledUpdate:andInImmediateFocus:))]
            fn sparkle_shows(&self, _update: &AnyObject, immediate_focus: bool) -> bool {
                immediate_focus && !self.ivars().busy.get()
            }

            #[unsafe(method(standardUserDriverWillHandleShowingUpdate:forUpdate:state:))]
            fn will_show(&self, sparkle_shows: bool, update: &AnyObject, _state: &AnyObject) {
                if !sparkle_shows {
                    // SAFETY: SUAppcastItem's non-null NSString property.
                    let version: Retained<NSString> = unsafe { msg_send![update, displayVersionString] };
                    self.remind(Some(version.to_string()));
                }
            }

            #[unsafe(method(standardUserDriverDidReceiveUserAttentionForUpdate:))]
            fn attended(&self, _update: &AnyObject) {
                self.remind(None);
            }

            #[unsafe(method(standardUserDriverWillFinishUpdateSession))]
            fn finishing(&self) {
                self.remind(None);
            }
        }
    );

    impl Delegate {
        fn new(mtm: MainThreadMarker, alarm: Alarm) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(Shared {
                pending: RefCell::new(None),
                busy: Cell::new(false),
                alarm,
            });
            // SAFETY: NSObject's designated initializer.
            unsafe { msg_send![super(this), init] }
        }

        /// Every window redraws, since the reminder and Settings show the change and Sparkle
        /// may now allow another check.
        fn remind(&self, pending: Option<String>) {
            *self.ivars().pending.borrow_mut() = pending;
            self.ivars().alarm.ring();
        }
    }
}
