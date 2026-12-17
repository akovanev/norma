//! What macOS adds to the menus by itself.

/// Keeps "AutoFill" and "Start Dictation…" out of the Edit menu, which
/// macOS adds to any menu of that name. They are for forms and for
/// speaking, not for code. "Emoji & Symbols" stays.
///
/// To be called before the app starts: the system reads these once. They
/// are set for this run only, and nothing is written to the user's
/// defaults.
pub fn keep_edit_menu_plain() {
    #[cfg(target_os = "macos")]
    {
        set_default(c"NSDisabledDictationMenuItem", true);
        // Not in Apple's documentation: the name is the one AppKit reads
        // on macOS 27, found by trying. On a system that does not know
        // it, the item stays.
        set_default(c"NSAutoFillSystemInsertMenuEnabled", false);
    }
}

/// Makes `value` what this process reads for `key` of the system's
/// defaults, unless the user set it themselves.
#[cfg(target_os = "macos")]
fn set_default(key: &std::ffi::CStr, value: bool) {
    use objc2::{
        class, msg_send,
        runtime::{AnyObject, Bool},
    };
    // SAFETY: plain Foundation calls with the argument types they are
    // declared with; every object is autoreleased or owned by Foundation.
    unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let key: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: key.as_ptr()];
        let value: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::new(value)];
        let both: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: value,
            forKey: key
        ];
        let _: () = msg_send![defaults, registerDefaults: both];
    }
}
