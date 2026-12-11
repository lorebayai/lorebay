use std::thread;

use crate::output;

pub(crate) fn open_browser(url: String) {
    // A launcher waiting on the desktop must not hold up polling or its deadline.
    let _ = thread::spawn(move || {
        if webbrowser::open(&url).is_err() {
            let _ = output::hint(
                "Could not open a browser. Open the printed link to continue signing in.",
            );
        }
    });
}
