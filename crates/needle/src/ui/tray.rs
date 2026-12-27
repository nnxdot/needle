//! Hide to tray: with it on, Needle has an icon in the notification area (the menu bar on
//! macOS), and closing (or "Hide to tray") hides the window while the music plays on. The icon's menu shows Needle
//! again, controls playback, or quits; clicking the icon shows Needle.
use super::{AppView, Event};
use gpui::*;

/// What the tray icon asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayAction {
    Show,
    Toggle,
    Next,
    Previous,
    Quit,
}

/// The icon, while hide to tray is on.
pub struct Tray {
    #[cfg(any(windows, target_os = "macos"))]
    icon: tray_icon::TrayIcon,
    #[cfg(target_os = "linux")]
    handle: ksni::blocking::Handle<LinuxTray>,
}

/// Linux: a StatusNotifierItem (KDE, GNOME with the AppIndicator extension, and most panels),
/// spoken over D-Bus, so no GTK.
#[cfg(target_os = "linux")]
pub struct LinuxTray {
    sender: crossbeam_channel::Sender<Event>,
    icons: Vec<ksni::Icon>,
    /// The tip: the song playing, or "Needle".
    tip: String,
}

#[cfg(target_os = "linux")]
impl LinuxTray {
    fn send(&self, action: TrayAction) {
        let _ = self.sender.send(Event::Tray(action));
    }
}

#[cfg(target_os = "linux")]
impl ksni::Tray for LinuxTray {
    fn id(&self) -> String {
        "needle".into()
    }
    fn title(&self) -> String {
        "Needle".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.tip.clone(),
            ..Default::default()
        }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayAction::Show);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let item = |label: &str, action: TrayAction| -> ksni::MenuItem<Self> {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |tray: &mut Self| tray.send(action)),
                ..Default::default()
            }
            .into()
        };
        vec![
            item("Show Needle", TrayAction::Show),
            ksni::MenuItem::Separator,
            item("Play / Pause", TrayAction::Toggle),
            item("Next", TrayAction::Next),
            item("Previous", TrayAction::Previous),
            ksni::MenuItem::Separator,
            item("Quit Needle", TrayAction::Quit),
        ]
    }
}

/// The logo at the sizes panels ask for, as ARGB32 in network byte order.
#[cfg(target_os = "linux")]
fn tray_icons() -> Vec<ksni::Icon> {
    let Ok(logo) = image::load_from_memory(include_bytes!("../../assets/needle-1024.png")) else {
        return Vec::new();
    };
    [22, 32, 48, 64]
        .into_iter()
        .map(|size| {
            let rgba = logo
                .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
                .to_rgba8();
            let data = rgba
                .pixels()
                .flat_map(|p| [p[3], p[0], p[1], p[2]])
                .collect();
            ksni::Icon {
                width: size as i32,
                height: size as i32,
                data,
            }
        })
        .collect()
}

#[cfg(target_os = "linux")]
impl Drop for Tray {
    fn drop(&mut self) {
        self.handle.shutdown();
    }
}

impl Tray {
    /// The icon's tip: the song playing, or "Needle".
    fn set_tip(&self, text: &str) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let _ = self.icon.set_tooltip(Some(text));
        }
        #[cfg(target_os = "linux")]
        {
            let text = text.to_string();
            self.handle.update(move |tray| tray.tip = text);
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let _ = text;
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn new(sender: crossbeam_channel::Sender<Event>) -> anyhow::Result<Self> {
        use tray_icon::{
            Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
            menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        };
        let menu = Menu::new();
        menu.append_items(&[
            &MenuItem::with_id("show", "Show Needle", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("toggle", "Play / Pause", true, None),
            &MenuItem::with_id("next", "Next", true, None),
            &MenuItem::with_id("previous", "Previous", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("quit", "Quit Needle", true, None),
        ])?;
        // The app icon Needle's build embeds as resource 1.
        #[cfg(windows)]
        let icon = Icon::from_resource(1, Some((32, 32)))?;
        // macOS: the logo, at the menu bar's size (22 points, twice that for sharp screens).
        #[cfg(target_os = "macos")]
        let icon = {
            let logo = image::load_from_memory(include_bytes!("../../assets/needle-1024.png"))?
                .resize(44, 44, image::imageops::FilterType::Lanczos3)
                .to_rgba8();
            let (width, height) = logo.dimensions();
            Icon::from_rgba(logo.into_raw(), width, height)?
        };
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Needle")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        let clicks = sender.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = clicks.send(Event::Tray(TrayAction::Show));
            }
        }));
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let action = match event.id.as_ref() {
                "show" => TrayAction::Show,
                "toggle" => TrayAction::Toggle,
                "next" => TrayAction::Next,
                "previous" => TrayAction::Previous,
                "quit" => TrayAction::Quit,
                _ => return,
            };
            let _ = sender.send(Event::Tray(action));
        })));
        Ok(Self { icon: tray })
    }
    #[cfg(target_os = "linux")]
    fn new(sender: crossbeam_channel::Sender<Event>) -> anyhow::Result<Self> {
        use ksni::blocking::TrayMethods;
        let tray = LinuxTray {
            sender,
            icons: tray_icons(),
            tip: "Needle".into(),
        };
        let handle = tray.spawn().map_err(|e| {
            anyhow::anyhow!("{e}. The desktop may not show tray icons (on GNOME, add the AppIndicator extension)")
        })?;
        Ok(Self { handle })
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    fn new(_sender: crossbeam_channel::Sender<Event>) -> anyhow::Result<Self> {
        anyhow::bail!("The tray is only on Windows, macOS, and Linux")
    }
}

/// Show or hide the whole window. Linux has no common way to hide a window, so there it is
/// minimized and brought back.
pub fn set_window_shown(window: &Window, shown: bool) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, ShowWindow};
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            // SAFETY: the handle is this window's, and it is alive while `window` is.
            unsafe {
                ShowWindow(win32.hwnd.get() as _, if shown { SW_SHOW } else { SW_HIDE });
            }
        }
    }
    #[cfg(not(windows))]
    if !shown {
        window.minimize_window();
    }
}

/// Cut `text` to at most `units` UTF-16 units (Windows' limit for a tray tip is 127), ending
/// with "…" when it was longer.
pub(super) fn cut_utf16(text: &str, units: usize) -> String {
    if text.encode_utf16().count() <= units {
        return text.to_string();
    }
    let mut out = String::new();
    // One unit is kept for the ellipsis.
    let mut used = 1;
    for c in text.chars() {
        used += c.len_utf16();
        if used > units {
            break;
        }
        out.push(c);
    }
    out.trim_end().to_string() + "…"
}

impl AppView {
    /// While a song plays, the window's title (the taskbar, Alt+Tab) and the tray icon's tip
    /// name it in full: "Title – Artist". Otherwise they say "Needle".
    pub(super) fn follow_title(&mut self, window: &mut Window) {
        let title = match &self.playback.current {
            Some(item) if self.playback.playing => {
                format!(
                    "{} – {}",
                    needle_core::video::shown_title(&item.track),
                    item.track.display_artist()
                )
            }
            _ => "Needle".to_string(),
        };
        #[cfg(feature = "glass-preview")]
        let title = if self.playback.playing {
            format!("{title} · Needle Glass Preview")
        } else {
            "Needle Glass Preview".to_string()
        };
        if title == self.window_title {
            return;
        }
        window.set_window_title(&title);
        if let Some(tray) = &self.tray {
            tray.set_tip(&cut_utf16(&title, 127));
        }
        self.window_title = title;
    }

    /// Add or remove the tray icon to match the setting.
    pub(super) fn apply_tray(&mut self) {
        if !self.settings.tray {
            self.tray = None;
            return;
        }
        if self.tray.is_none() {
            match Tray::new(self.sender.clone()) {
                Ok(tray) => {
                    tray.set_tip(&cut_utf16(&self.window_title, 127));
                    self.tray = Some(tray)
                }
                Err(error) => {
                    needle_core::logfile::error(format!("Tray icon: {error:#}"));
                    // Saved off, so the next start does not fail the same way again.
                    self.settings.tray = false;
                    self.persist_settings();
                    self.fail(format!("Needle could not add its tray icon: {error:#}"));
                }
            }
        }
    }

    /// Hide the window; the music plays on and the tray icon brings it back.
    pub(super) fn hide_to_tray(&mut self, window: &mut Window) {
        if self.tray.is_none() {
            return;
        }
        self.hidden = true;
        set_window_shown(window, false);
    }

    pub(super) fn show_from_tray(&mut self, window: &mut Window) {
        self.hidden = false;
        set_window_shown(window, true);
        window.activate_window();
    }

    pub(super) fn tray_action(
        &mut self,
        action: TrayAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use needle_core::audio::Command;
        match action {
            TrayAction::Show => self.show_from_tray(window),
            TrayAction::Toggle => self.player.send(Command::Toggle),
            TrayAction::Next => self.player.send(Command::Next),
            TrayAction::Previous => self.player.send(Command::Previous),
            TrayAction::Quit => {
                self.tray = None;
                cx.quit();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cut_utf16;

    #[test]
    fn tray_tip_fits_windows_limit() {
        assert_eq!(cut_utf16("Short", 127), "Short");
        let long = "Symphony No. 9 in D minor ".repeat(10);
        let cut = cut_utf16(&long, 127);
        assert!(cut.encode_utf16().count() <= 127);
        assert!(cut.ends_with('\u{2026}'));
        // Characters outside the basic plane take two units and are never split.
        let wide = "\u{1F3B5}".repeat(100);
        let cut = cut_utf16(&wide, 127);
        assert!(cut.encode_utf16().count() <= 127);
        assert_eq!(cut.chars().filter(|c| *c == '\u{1F3B5}').count(), 63);
    }
}
