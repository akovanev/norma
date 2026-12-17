//! The app's own picture where the system shows running apps.

/// Shows Orion's icon in the Dock and the app switcher of macOS.
///
/// An app in a bundle gets its icon from the bundle; one started as a
/// plain program (`cargo run`) has the system's blank one until it says
/// otherwise. To be called on the main thread once the app has started.
/// On Windows the icon is in the executable (`build.rs`), where the system
/// and GPUI's windows find it by themselves.
pub fn show_in_dock() {
    #[cfg(target_os = "macos")]
    {
        use objc2::{class, msg_send, runtime::AnyObject};

        /// Half the size of the largest the Dock draws, twice over for a
        /// dense screen. Made by `assets/icon/make.sh`.
        static PICTURE: &[u8] = include_bytes!("../../assets/icon/orion-512.png");

        // SAFETY: plain Foundation and AppKit calls with the argument
        // types they are declared with, on the main thread. The data is
        // not copied and lives as long as the program; the image is
        // released here once the app holds it.
        unsafe {
            let data: *mut AnyObject = msg_send![
                class!(NSData),
                dataWithBytesNoCopy: PICTURE.as_ptr() as *mut std::ffi::c_void,
                length: PICTURE.len(),
                freeWhenDone: false
            ];
            let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
            let image: *mut AnyObject = msg_send![image, initWithData: data];
            if image.is_null() {
                return;
            }
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, setApplicationIconImage: image];
            let _: () = msg_send![image, release];
        }
    }
}
