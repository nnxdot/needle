//! Needle's Apple Music player: the host side of the Apple Music player page
//! (`assets/apple-music-player/`, contract in its `PROTOCOL.md`).
//!
//! On Windows, [`Player`] owns a WebView2 that is never shown and never takes focus. It serves
//! the page at `https://needle.localhost` by WebView2's virtual host mapping, allows play
//! without a click, and shows Apple's sign-in page in a normal small window only while the
//! listener signs in. Calls go to the page as messages; the page's messages come back as
//! [`Event`]s on a channel.
//!
//! The crate never keeps the Music User Token. It hands it over in [`Event::Authorized`];
//! the caller stores it (Needle's secrets) and gives it back in [`Configure::user_token`].
//!
//! On other systems only the protocol types are here, and on Linux the web sign-in window.

mod protocol;
pub use protocol::*;

#[cfg(windows)]
mod windows_host;
#[cfg(windows)]
pub use windows_host::{Options, Player, StartError};

/// The web sign-in window's rules that every system shares (the done page, the account
/// number, trusted popups, safe page values), and the Linux helper's messages.
pub mod sign_in_rules;

/// A service's own sign-in page in a shown window, its cookie site's cookies read at the done
/// page (Windows; see the module notes).
#[cfg(windows)]
pub mod sign_in;

/// A service's own sign-in page in a shown window (Linux: the `needle-web-sign-in` helper,
/// WebKitGTK; see the module notes). The same names as the Windows `sign_in`.
#[cfg(target_os = "linux")]
#[path = "sign_in_linux.rs"]
pub mod sign_in;

/// The page's host name. Apple's player runs in this secure context.
pub const PAGE_HOST: &str = "needle.localhost";
/// The address the host loads.
pub const PAGE_URL: &str = "https://needle.localhost/index.html";

/// The page's files, built into the program: (file name, contents).
/// The host writes them to a folder and maps that folder to [`PAGE_HOST`].
pub const PAGE_FILES: &[(&str, &str)] = &[
    (
        "index.html",
        include_str!("../../../assets/apple-music-player/index.html"),
    ),
    (
        "player.js",
        include_str!("../../../assets/apple-music-player/player.js"),
    ),
];
