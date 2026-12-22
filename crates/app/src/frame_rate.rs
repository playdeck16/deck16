// SPDX-License-Identifier: GPL-3.0-only

//! Lets the page draw as often as the display shows a picture.
//!
//! The web view of macOS holds a page at about 60 pictures a second, also on
//! a display that shows 120. A box that turns under the pointer is drawn by
//! the page, picture for picture, so it moved half as smoothly as it could.
//!
//! WebKit has a switch for this among its features. It is not part of the
//! public interface, so every step asks first whether it is there; without
//! it everything stays as it was. Other systems draw at the rate of the
//! display by themselves.

use tauri::{Runtime, WebviewWindow};

#[cfg(not(target_os = "macos"))]
pub fn follow_the_display<R: Runtime>(_: &WebviewWindow<R>) {}

#[cfg(target_os = "macos")]
pub fn follow_the_display<R: Runtime>(window: &WebviewWindow<R>) {
    // An error only means that the page keeps its 60 pictures.
    let _ = window.with_webview(|view| {
        // SAFETY: Tauri hands out its living web view, on the main thread.
        unsafe { mac::switch_off_the_limit(view.inner().cast()) };
    });
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, sel};
    use std::ffi::{c_char, CStr};

    /// The feature that holds a page near 60 pictures a second.
    const LIMIT: &CStr = c"PreferPageRenderingUpdatesNear60FPSEnabled";

    /// # Safety
    /// `view` must be a living `WKWebView`, and this the main thread.
    pub unsafe fn switch_off_the_limit(view: *mut AnyObject) {
        let Some(class) = AnyClass::get(c"WKPreferences") else {
            return;
        };
        let known = class.class_method(sel!(_features)).is_some()
            && class
                .instance_method(sel!(_setEnabled:forFeature:))
                .is_some();
        let Some(view) = (unsafe { view.as_ref() }) else {
            return;
        };
        if !known {
            return;
        }
        // SAFETY: the messages below have the arguments and results that
        // WebKit gives these methods; both were asked for above, and the
        // rest is public.
        unsafe {
            let configuration: *mut AnyObject = msg_send![view, configuration];
            let preferences: *mut AnyObject = msg_send![configuration, preferences];
            let features: *mut AnyObject = msg_send![class, _features];
            if preferences.is_null() || features.is_null() {
                return;
            }
            let count: usize = msg_send![features, count];
            for at in 0..count {
                let feature: *mut AnyObject = msg_send![features, objectAtIndex: at];
                let key: *mut AnyObject = msg_send![feature, key];
                if key.is_null() {
                    continue;
                }
                let name: *const c_char = msg_send![key, UTF8String];
                if !name.is_null() && CStr::from_ptr(name) == LIMIT {
                    let _: () = msg_send![preferences, _setEnabled: false, forFeature: feature];
                }
            }
        }
    }
}
