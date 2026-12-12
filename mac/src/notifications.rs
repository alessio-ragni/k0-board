//! Notifications through UNUserNotificationCenter, with a click that hands back the story id.
//! Main thread only.
//!
//! macOS delivers them only to a signed `.app` bundle it knows about: run unbundled
//! (`cargo run`) the notification centre would throw, so [`Notifications::new`] returns `None`
//! and the menu shows no Notifications entry ([`NotificationsSwitch::Unavailable`]).
//!
//! There is one way to notify and no other: the old `osascript … display notification` fallback
//! posted banners that belonged to Script Editor, which opened a file dialog when clicked.
//!
//! ```ignore
//! let notifications = Notifications::new(mtm, |story| open_story(story));
//! // on every look at the board:
//! notifications.refresh();
//! for notice in rules.pass(&snapshot, settings.notifications, |s| looking_at(s)) {
//!     notifications.post(&notice);
//! }
//! ```

use std::cell::Cell;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{MainThreadMarker, NSBundle, NSError, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSettings,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use crate::notify::{self, Notice};
use crate::tray::NotificationsSwitch;

/// What macOS currently thinks of this app's notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    NotDetermined,
    Denied,
    Allowed,
    /// Delivered quietly, to Notification Centre only.
    Quiet,
    Other(isize),
}

impl Permission {
    fn of(raw: isize) -> Permission {
        match UNAuthorizationStatus(raw) {
            UNAuthorizationStatus::NotDetermined => Permission::NotDetermined,
            UNAuthorizationStatus::Denied => Permission::Denied,
            UNAuthorizationStatus::Authorized => Permission::Allowed,
            UNAuthorizationStatus::Provisional => Permission::Quiet,
            _ => Permission::Other(raw),
        }
    }

    /// True only when a notification posted now would actually be delivered.
    pub fn can_notify(self) -> bool {
        matches!(self, Permission::Allowed | Permission::Quiet)
    }

    fn describe(self) -> String {
        match self {
            Permission::Allowed => "allowed".into(),
            Permission::Quiet => "allowed quietly".into(),
            Permission::Denied => "denied".into(),
            Permission::NotDetermined => "not granted — macOS has not registered this app".into(),
            Permission::Other(n) => format!("in an unknown state ({n})"),
        }
    }
}

struct Ivars {
    on_click: Box<dyn Fn(i64)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; Delegate does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Clicking the notification goes straight to that story's session.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &block2::DynBlock<dyn Fn()>,
        ) {
            let id = response.notification().request().identifier().to_string();
            if let Some(story) = notify::story_of(&id) {
                (self.ivars().on_click)(story);
            }
            completion.call(());
        }

        /// Shown even when K0 Desk is in front: the person may be on another tab.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::Sound,));
        }
    }
);

/// True when this process runs from a `.app` bundle with an identifier — the only case in which
/// macOS will deliver its notifications.
pub fn bundled() -> bool {
    let main = NSBundle::mainBundle();
    main.bundleIdentifier().is_some() && main.bundlePath().to_string().ends_with(".app")
}

/// Straight to System Settings → Notifications: the one place a refusal can be undone.
pub fn open_settings() {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(
        "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
    )) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

pub struct Notifications {
    center: Retained<UNUserNotificationCenter>,
    _delegate: Retained<Delegate>,
    /// Written from the settings callback, on another queue.
    status: Arc<AtomicIsize>,
    logged: Cell<Option<Permission>>,
    ticks_before_asking: Cell<u32>,
}

impl Notifications {
    /// `on_click` gets the story id of the notification clicked. `None` outside a `.app` bundle.
    pub fn new(mtm: MainThreadMarker, on_click: impl Fn(i64) + 'static) -> Option<Notifications> {
        if !bundled() {
            eprintln!("k0: notifications need K0 Desk to run from its .app bundle; they are off");
            return None;
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = Delegate::alloc(mtm).set_ivars(Ivars { on_click: Box::new(on_click) });
        // SAFETY: plain NSObject init.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        // The centre holds it weakly: `self` keeps it alive.
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let me = Notifications {
            center,
            _delegate: delegate,
            status: Arc::new(AtomicIsize::new(UNAuthorizationStatus::NotDetermined.0)),
            logged: Cell::new(None),
            ticks_before_asking: Cell::new(0),
        };
        me.refresh();
        Some(me)
    }

    /// Reads the permission again — call it on every look at the board, so somebody who has just
    /// switched K0 Desk on in System Settings sees the menu change within seconds. Never
    /// remembered from one answer at launch: at login the notification service may not be up.
    ///
    /// Asking is kept slow: only while never asked, and at most once every 15 calls (half a
    /// minute at one call every two seconds), because a failed request leaves the status as it was.
    pub fn refresh(&self) {
        let status = Arc::clone(&self.status);
        let block = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            // SAFETY: macOS hands a valid settings object for the duration of the call.
            let raw = unsafe { settings.as_ref() }.authorizationStatus().0;
            status.store(raw, Ordering::Relaxed);
        });
        self.center.getNotificationSettingsWithCompletionHandler(&block);

        let now = self.permission();
        if self.logged.get() != Some(now) {
            self.logged.set(Some(now));
            eprintln!("k0: notifications are {}", now.describe());
        }
        if now != Permission::NotDetermined {
            return;
        }
        let ticks = self.ticks_before_asking.get();
        if ticks > 0 {
            self.ticks_before_asking.set(ticks - 1);
            return;
        }
        self.ticks_before_asking.set(15);
        let answer = RcBlock::new(|granted: Bool, error: *mut NSError| {
            // SAFETY: a null or valid NSError, per the API.
            if let Some(error) = unsafe { error.as_ref() } {
                eprintln!("k0: macOS refused the notification permission: {}", error.localizedDescription());
            } else if !granted.as_bool() {
                eprintln!("k0: the notification permission was declined");
            }
            // Whatever the answer, the next refresh reports it.
        });
        self.center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &answer,
        );
    }

    /// As of the last [`Notifications::refresh`] that came back.
    pub fn permission(&self) -> Permission {
        Permission::of(self.status.load(Ordering::Relaxed))
    }

    /// For [`crate::tray::model`]: the app's own switch when macOS allows, otherwise "blocked".
    pub fn switch(&self, on: bool) -> NotificationsSwitch {
        if self.permission().can_notify() { NotificationsSwitch::Allowed { on } } else { NotificationsSwitch::Blocked }
    }

    /// Posts it now, with the default sound. Does nothing while macOS refuses.
    pub fn post(&self, notice: &Notice) {
        if !self.permission().can_notify() {
            return;
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notice.title));
        content.setBody(&NSString::from_str(&notice.body));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&notice.identifier),
            &content,
            None,
        );
        let done = RcBlock::new(|error: *mut NSError| {
            // SAFETY: a null or valid NSError, per the API.
            if let Some(error) = unsafe { error.as_ref() } {
                eprintln!("k0: the notification was not delivered: {}", error.localizedDescription());
            }
        });
        self.center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test binary is not a .app: notifications must say so rather than let macOS throw.
    #[test]
    fn unbundled_is_detected() {
        assert!(!bundled());
    }

    #[test]
    fn permissions_that_deliver() {
        assert!(Permission::of(2).can_notify());
        assert!(Permission::of(3).can_notify());
        assert!(!Permission::of(0).can_notify());
        assert!(!Permission::of(1).can_notify());
        assert_eq!(Permission::of(9), Permission::Other(9));
    }
}
