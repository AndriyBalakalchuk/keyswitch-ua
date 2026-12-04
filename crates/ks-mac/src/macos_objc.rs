//! Objective-C runtime helpers shared across macOS layers.
#![cfg_attr(target_os = "macos", expect(unsafe_code, reason = "calls into the macOS system libraries"))]

use std::ffi::{CStr, CString, c_char};

use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

pub type Id = *mut AnyObject;

/// An autoreleased `NSString`.
pub fn string(text: &str) -> Id {
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: the C string outlives the message, which copies it.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
}

/// The characters of an `NSString`.
#[cfg_attr(target_os = "macos", expect(clippy::not_unsafe_ptr_arg_deref, reason = "the reference is an object the system handed over"))]
pub fn text_of(reference: Id) -> String {
    if reference.is_null() {
        return String::new();
    }
    // SAFETY: the object is an NSString; the bytes stay valid for this conversion.
    unsafe {
        let characters: *const c_char = msg_send![reference, UTF8String];
        if characters.is_null() { String::new() } else { CStr::from_ptr(characters).to_string_lossy().into_owned() }
    }
}

/// Process ID and localized name of the frontmost application.
#[must_use]
pub fn frontmost_application() -> (i32, String) {
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: plain messages to shared objects of AppKit.
        unsafe {
            let workspace: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
            let application: Id = msg_send![workspace, frontmostApplication];
            if application.is_null() {
                return (0, String::new());
            }
            let process: i32 = msg_send![application, processIdentifier];
            let name: Id = msg_send![application, localizedName];
            (process, text_of(name))
        }
    })
}
