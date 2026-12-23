//! The icon in the menu bar and its menu.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBitmapImageRep, NSControlStateValueOff,
    NSControlStateValueOn, NSDeviceRGBColorSpace, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSWorkspace,
    NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSSize, NSString};

use super::app::{self, State};
use super::login;
use crate::settings;

const ACCESS_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the class has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MarginDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        /// Opening Margin again while it runs: show the settings.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, _windows: bool) -> bool {
            open_settings();
            false
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _note: &NSNotification) {
            app::shut_down();
        }
    }

    impl Delegate {
        #[unsafe(method(marginSettings:))]
        fn settings(&self, _sender: Option<&AnyObject>) {
            open_settings();
        }

        #[unsafe(method(marginAccess:))]
        fn access(&self, _sender: Option<&AnyObject>) {
            open(ACCESS_SETTINGS);
        }

        #[unsafe(method(marginToggle:))]
        fn toggle(&self, _sender: Option<&AnyObject>) {
            // the running app notices the changed file, like a change on the settings page
            let mut s = settings::load();
            s.enabled = !s.enabled;
            settings::save(&s);
        }

        #[unsafe(method(marginLogin:))]
        fn login(&self, _sender: Option<&AnyObject>) {
            if let Err(e) = login::set(!login::enabled()) {
                crate::log::error(format!("start at login: {e}"));
            }
            MENU.with_borrow(|m| {
                if let Some(m) = m {
                    m.login.setState(tick(login::enabled()));
                }
            });
        }

        #[unsafe(method(marginLog:))]
        fn log(&self, _sender: Option<&AnyObject>) {
            open(&crate::log::file_path().to_string_lossy());
        }

        #[unsafe(method(marginQuit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            quit();
        }

        #[unsafe(method(marginWoke:))]
        fn woke(&self, _note: &NSNotification) {
            let _ = app::with(|a| a.woke_up());
        }
    }
);

struct Menu {
    status: Retained<NSMenuItem>,
    access: Retained<NSMenuItem>,
    on: Retained<NSMenuItem>,
    login: Retained<NSMenuItem>,
    // kept alive: AppKit only points at these
    _icon: Retained<NSStatusItem>,
    _delegate: Retained<Delegate>,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

fn tick(on: bool) -> isize {
    if on { NSControlStateValueOn } else { NSControlStateValueOff }
}

fn open(what: &str) {
    super::actions::start("/usr/bin/open", &[what]);
}

/// Opens the settings page in the browser; the page is served by this program.
pub fn open_settings() {
    match crate::web::background() {
        Ok(url) => open(&url),
        Err(e) => crate::log::error(format!("could not start the settings page: {e}")),
    }
}

pub fn quit() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).terminate(None);
    }
}

/// Margin's icon as a template image, which macOS colors to suit the menu bar.
fn icon() -> Option<Retained<NSImage>> {
    const PX: isize = 36; // 18 points on a Retina screen
    let pixels = crate::icon_art::icon_pixels(PX as i32);
    // SAFETY: a null `planes` makes the image own its memory: PX rows of PX * 4 bytes, filled below.
    unsafe {
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), PX, PX, 8, 4, true, false, NSDeviceRGBColorSpace, PX * 4, 32,
        )?;
        let data = rep.bitmapData();
        if data.is_null() {
            return None;
        }
        for (i, p) in pixels.chunks_exact(4).enumerate() {
            // black, with only the shape in the alpha channel
            std::ptr::copy_nonoverlapping([0, 0, 0, p[3]].as_ptr(), data.add(i * 4), 4);
        }
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(18.0, 18.0));
        image.addRepresentation(&rep);
        image.setTemplate(true);
        Some(image)
    }
}

/// Puts the icon in the menu bar. Returns the application, ready to run.
pub fn install(mtm: MainThreadMarker) -> Retained<NSApplication> {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory); // no Dock icon

    let delegate = Delegate::alloc(mtm).set_ivars(());
    // SAFETY: NSObject's plain init.
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let target: &AnyObject = delegate.as_ref();
    // SAFETY: the method exists on the delegate, which lives as long as the program.
    unsafe {
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
            target,
            sel!(marginWoke:),
            Some(NSWorkspaceDidWakeNotification),
            None,
        );
    }

    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let item = |title: &str, action: Option<Sel>, key: &str| {
        // SAFETY: every action is a method of the delegate above.
        let item = unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), action, &NSString::from_str(key));
            item.setTarget(Some(target));
            item
        };
        menu.addItem(&item);
        item
    };
    let line = || menu.addItem(&NSMenuItem::separatorItem(mtm));

    let status = item("Starting\u{2026}", None, "");
    status.setEnabled(false);
    let access = item("Allow in System Settings\u{2026}", Some(sel!(marginAccess:)), "");
    access.setHidden(true);
    line();
    item("Settings\u{2026}", Some(sel!(marginSettings:)), ",");
    let on = item("On", Some(sel!(marginToggle:)), "");
    let login = item("Start at login", Some(sel!(marginLogin:)), "");
    login.setState(tick(login::enabled()));
    login.setEnabled(login::available());
    item("Open log", Some(sel!(marginLog:)), "");
    line();
    item("Quit Margin", Some(sel!(marginQuit:)), "q");

    let icon_item = NSStatusBar::systemStatusBar().statusItemWithLength(-2.0); // square
    if let Some(button) = icon_item.button(mtm) {
        match icon() {
            Some(image) => button.setImage(Some(&image)),
            None => button.setTitle(&NSString::from_str("Margin")),
        }
    }
    icon_item.setMenu(Some(&menu));

    MENU.with_borrow_mut(|m| *m = Some(Menu { status, access, on, login, _icon: icon_item, _delegate: delegate }));
    app
}

/// Shows the state in the menu.
pub fn show(state: State, enabled: bool) {
    let text = match state {
        State::On => "Margin is on",
        State::Off => "Margin is off",
        State::NoPermission => "Margin needs the Accessibility permission",
        State::NoTrackpad => "No trackpad found",
        State::Unsupported => "This macOS version isn't supported yet",
    };
    MENU.with_borrow(|m| {
        if let Some(m) = m {
            m.status.setTitle(&NSString::from_str(text));
            m.access.setHidden(state != State::NoPermission);
            m.on.setState(tick(enabled));
        }
    });
}
