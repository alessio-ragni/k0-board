//! The system clipboard for [`crate::clipboard::ImagePaste`], and whether Terminal is in front.
//! Main thread only.
//!
//! ```ignore
//! let mut paste = ImagePaste::new(clipboard::folder(&k0_home), launch_secs);
//! let mut pb = SystemPasteboard::new();
//! // every 0.3 s, while the setting is on:
//! paste.tick(&mut pb, terminal_in_front(), clipboard::write_file);
//! // every ten minutes:
//! clipboard::sweep(&clipboard::folder(&k0_home));
//! ```

use objc2::rc::Retained;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypePNG, NSPasteboardTypeString,
    NSPasteboardTypeTIFF, NSWorkspace,
};
use objc2_foundation::{NSData, NSDictionary, NSString};

use crate::clipboard::Pasteboard;

pub const TERMINAL: &str = "com.apple.Terminal";

/// True when Terminal.app is the front application.
pub fn terminal_in_front() -> bool {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .and_then(|app| app.bundleIdentifier())
        .is_some_and(|id| id.to_string() == TERMINAL)
}

pub struct SystemPasteboard {
    pb: Retained<NSPasteboard>,
}

impl SystemPasteboard {
    pub fn new() -> SystemPasteboard {
        SystemPasteboard { pb: NSPasteboard::generalPasteboard() }
    }
}

/// Puts one text on the clipboard in two forms: an application takes the formatted one if it can,
/// the plain one if it cannot.
pub fn write_formatted(plain: &str, html: &str) {
    write_formatted_on(&NSPasteboard::generalPasteboard(), plain, html);
}

fn write_formatted_on(pb: &NSPasteboard, plain: &str, html: &str) {
    pb.clearContents();
    // SAFETY: the pasteboard type statics are valid NSStrings.
    let (as_html, as_text) = unsafe { (NSPasteboardTypeHTML, NSPasteboardTypeString) };
    pb.setString_forType(&NSString::from_str(html), as_html);
    pb.setString_forType(&NSString::from_str(plain), as_text);
}

impl Default for SystemPasteboard {
    fn default() -> Self {
        SystemPasteboard::new()
    }
}

impl Pasteboard for SystemPasteboard {
    fn change_count(&self) -> i64 {
        self.pb.changeCount() as i64
    }

    fn image_png(&self) -> Option<Vec<u8>> {
        // SAFETY: the pasteboard type statics are valid NSStrings.
        let (string, png, tiff) = unsafe { (NSPasteboardTypeString, NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
        if self.pb.stringForType(string).is_some() {
            return None;
        }
        if let Some(data) = self.pb.dataForType(png) {
            return Some(data.to_vec());
        }
        let tiff = self.pb.dataForType(tiff)?;
        let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
        // SAFETY: an empty properties dictionary is valid.
        let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(png.to_vec())
    }

    fn set_string(&mut self, s: &str) -> i64 {
        self.pb.clearContents();
        // SAFETY: valid pasteboard type static.
        self.pb.setString_forType(&NSString::from_str(s), unsafe { NSPasteboardTypeString });
        self.change_count()
    }

    fn set_png(&mut self, png: &[u8]) -> i64 {
        self.pb.clearContents();
        // SAFETY: valid pasteboard type static.
        self.pb.setData_forType(Some(&NSData::with_bytes(png)), unsafe { NSPasteboardTypePNG });
        self.change_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formatted_text_is_there_in_both_forms() {
        // A pasteboard of its own: never the one somebody is using.
        let pb = NSPasteboard::pasteboardWithUniqueName();
        write_formatted_on(&pb, "*Perché* sì", "<strong>Perché</strong> sì");
        // SAFETY: the pasteboard type statics are valid NSStrings.
        let (as_html, as_text) = unsafe { (NSPasteboardTypeHTML, NSPasteboardTypeString) };
        let read = |kind| pb.stringForType(kind).map(|s| s.to_string());
        assert_eq!(read(as_text).as_deref(), Some("*Perché* sì"));
        assert_eq!(read(as_html).as_deref(), Some("<strong>Perché</strong> sì"));
    }
}
