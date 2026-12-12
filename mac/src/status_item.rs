//! The menu-bar item, drawn from a [`TrayModel`]. Main thread only.
//!
//! ```ignore
//! let tray = StatusItem::new(mtm, move |action| tx.unbounded_send(action).ok());
//! // on every look at the board (the Swift app did every 2 s):
//! tray.draw(&k0_mac::tray::model(snapshot.as_ref(), switch));
//! ```
//!
//! The callback runs inside AppKit's menu tracking: hand the [`Action`] over (a channel, a
//! spawn) rather than doing long work there.

use std::cell::RefCell;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezierPath, NSCellImagePosition, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags,
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::tray::{self, Action, Entry, Icon, Tint, TrayModel};

struct Ivars {
    entries: RefCell<Vec<Entry>>,
    on_action: Box<dyn Fn(Action)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; MenuTarget does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    impl MenuTarget {
        #[unsafe(method(choose:))]
        fn choose(&self, sender: &NSMenuItem) {
            let index = sender.tag();
            let entry = usize::try_from(index).ok().and_then(|i| self.ivars().entries.borrow().get(i).cloned());
            let Some(entry) = entry else { return };
            let Some(action) = tray::click(&entry) else { return };
            if let Action::Mode(chosen) = action {
                // The tick moves at once; the real one comes with the next draw.
                if let Some(menu) = unsafe { sender.menu() } {
                    let mut entries = self.ivars().entries.borrow_mut();
                    for (i, e) in entries.iter_mut().enumerate() {
                        if let Entry::Item(item) = e
                            && let Some(Action::Mode(m)) = item.action
                        {
                            item.checked = m == chosen;
                            if let Some(mi) = menu.itemWithTag(i as isize) {
                                mi.setState(if item.checked { NSControlStateValueOn } else { NSControlStateValueOff });
                            }
                        }
                    }
                }
            }
            (self.ivars().on_action)(action);
        }
    }
);

/// The item in the menu bar. Dropping it removes it.
pub struct StatusItem {
    item: Retained<NSStatusItem>,
    target: Retained<MenuTarget>,
    mtm: MainThreadMarker,
}

impl StatusItem {
    /// Puts the item in the menu bar, empty until the first [`StatusItem::draw`].
    pub fn new(mtm: MainThreadMarker, on_action: impl Fn(Action) + 'static) -> StatusItem {
        let target = MenuTarget::alloc(mtm)
            .set_ivars(Ivars { entries: RefCell::new(Vec::new()), on_action: Box::new(on_action) });
        // SAFETY: plain NSObject init.
        let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let me = StatusItem { item, target, mtm };
        me.draw_icon(Icon { tint: Tint::Grey, filled: false }, "", "k0");
        me
    }

    /// Redraws icon, count, tooltip and menu.
    pub fn draw(&self, model: &TrayModel) {
        self.draw_icon(model.icon, &model.count_title(), &model.tooltip);
        let menu = NSMenu::new(self.mtm);
        // Items without an action are greyed out by hand, not by automatic enabling.
        menu.setAutoenablesItems(false);
        for (i, entry) in model.entries.iter().enumerate() {
            match entry {
                Entry::Separator => menu.addItem(&NSMenuItem::separatorItem(self.mtm)),
                Entry::Item(it) => {
                    let key = it.key.map(String::from).unwrap_or_default();
                    // SAFETY: `choose:` is defined on the target above with this signature.
                    let mi = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(self.mtm),
                            &NSString::from_str(&it.title),
                            it.action.as_ref().map(|_| sel!(choose:)),
                            &NSString::from_str(&key),
                        )
                    };
                    if it.key.is_some() {
                        mi.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
                    }
                    mi.setTag(i as isize);
                    mi.setEnabled(it.action.is_some());
                    if it.action.is_some() {
                        // SAFETY: the target outlives the menu (both owned by self).
                        unsafe { mi.setTarget(Some(&self.target)) };
                    }
                    mi.setState(if it.checked { NSControlStateValueOn } else { NSControlStateValueOff });
                    if let Some(tint) = it.dot {
                        mi.setImage(Some(&dot(tint)));
                    }
                    if let Some(tip) = &it.tooltip {
                        mi.setToolTip(Some(&NSString::from_str(tip)));
                    }
                    menu.addItem(&mi);
                }
            }
        }
        *self.target.ivars().entries.borrow_mut() = model.entries.clone();
        self.item.setMenu(Some(&menu));
    }

    fn draw_icon(&self, icon: Icon, count: &str, tooltip: &str) {
        if let Some(button) = self.item.button(self.mtm) {
            button.setImage(Some(&note(icon)));
            button.setTitle(&NSString::from_str(count));
            button.setImagePosition(NSCellImagePosition::ImageLeft);
            button.setToolTip(Some(&NSString::from_str(tooltip)));
        }
    }
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

fn colour(tint: Tint) -> Retained<NSColor> {
    let (r, g, b) = tint.rgb();
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

fn image(side: f64, draw: impl Fn(NSRect) + 'static) -> Retained<NSImage> {
    let block = RcBlock::new(move |rect: NSRect| -> Bool {
        draw(rect);
        Bool::YES
    });
    let img = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), false, &block);
    img.setTemplate(false);
    img
}

/// A small rounded square like a sticky note: filled with the tint, or a grey outline.
fn note(icon: Icon) -> Retained<NSImage> {
    image(14.0, move |_| {
        let rect = NSRect::new(NSPoint::new(1.0, 1.0), NSSize::new(12.0, 12.0));
        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, 2.5, 2.5);
        let c = colour(icon.tint);
        if icon.filled {
            c.setFill();
            path.fill();
        } else {
            c.setStroke();
            path.setLineWidth(1.5);
            path.stroke();
        }
    })
}

/// The coloured dot in front of a story in the menu.
fn dot(tint: Tint) -> Retained<NSImage> {
    image(9.0, move |_| {
        colour(tint).setFill();
        NSBezierPath::bezierPathWithOvalInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(9.0, 9.0))).fill();
    })
}
