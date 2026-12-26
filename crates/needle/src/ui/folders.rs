//! Browse by folder on disk: the music folders, then each folder's subfolders above the songs
//! directly in it.
use super::widgets::SidewaysOnly as _;
use super::{
    AppView, Event, Page, pal,
    widgets::{cover, display, faint, glyph, meta},
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants};
use needle_core::browse::Subfolder;

pub(super) struct FolderCard {
    pub(super) path: String,
    pub(super) songs: Option<usize>,
    pub(super) art: Vec<String>,
}

fn folder_card(library: &needle_core::database::Library, path: String) -> FolderCard {
    let rule = format!(
        "path starts with {} order by added_at desc",
        needle_core::query::quote(&needle_core::folder_playlist::with_separator(&path))
    );
    let page = library.search_page(&rule, 0, 48).ok();
    let mut art = vec![];
    if let Some(page) = &page {
        for file in page.tracks.iter().filter_map(|t| t.artwork.as_ref()) {
            if !art.contains(file) {
                art.push(file.clone());
            }
            if art.len() == 4 {
                break;
            }
        }
    }
    FolderCard {
        path,
        songs: page.map(|p| p.total),
        art,
    }
}

fn folder_contains(root: &str, path: &str) -> bool {
    let base = root.trim_end_matches(['\\', '/']);
    let Some(head) = path.get(..base.len()) else {
        return false;
    };
    (if cfg!(windows) {
        head.eq_ignore_ascii_case(base) || head.to_lowercase() == base.to_lowercase()
    } else {
        head == base
    }) && (path.len() == base.len() || path[base.len()..].starts_with(['\\', '/']))
}

/// How a path is shown: without Windows' long-path prefix.
pub fn shown(path: &str) -> &str {
    path.trim_start_matches("\\\\?\\")
}

/// The last part of a path.
pub fn name_of(path: &str) -> String {
    let path = path.trim_end_matches(['\\', '/']);
    path.rsplit(['\\', '/'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(shown(path))
        .to_string()
}

impl AppView {
    /// "Add to playlist…" on a folder: every library song in it and its own folders, at the
    /// playlist's end, in one change (`needle_core::folder_playlist`), off this thread.
    pub(super) fn add_folder_to_playlist(&mut self, folder: &str, playlist: &str, name: &str) {
        if !self.folders_busy.insert(folder.to_string()) {
            return;
        }
        let (library, sender) = (self.library.clone(), self.sender.clone());
        let (folder, playlist, name) = (folder.to_string(), playlist.to_string(), name.to_string());
        std::thread::spawn(move || {
            let result =
                needle_core::folder_playlist::add_folder_to_playlist(&library, &playlist, &folder)
                    .map(|added| (added_line(&added, &name), None))
                    .map_err(|e| sentence(&format!("{e:#}")));
            let _ = sender.send(Event::FolderPlaylist(folder, result));
        });
    }

    /// "New playlist from this folder": made off this thread; it opens when made.
    pub(super) fn make_folder_playlist(&mut self, folder: &str, name: &str, follow: bool) {
        if !self.folders_busy.insert(folder.to_string()) {
            return;
        }
        let (library, sender) = (self.library.clone(), self.sender.clone());
        let (folder, name) = (folder.to_string(), name.to_string());
        std::thread::spawn(move || {
            let result = needle_core::folder_playlist::new_playlist_from_folder(
                &library, &folder, &name, follow,
            )
            .map(|id| {
                let shown = if name.trim().is_empty() {
                    needle_core::folder_playlist::folder_name(&folder)
                } else {
                    name.trim().to_string()
                };
                (format!("Made “{shown}”."), Some(id))
            })
            .map_err(|e| sentence(&format!("{e:#}")));
            let _ = sender.send(Event::FolderPlaylist(folder, result));
        });
    }

    /// A folder at work: its row's small sign.
    pub(super) fn folder_busy_sign(&self, folder: &str, cx: &App) -> Option<AnyElement> {
        self.folders_busy
            .contains(folder.trim_end_matches(['\\', '/']))
            .then(|| faint("Adding…", cx).flex_shrink_0().into_any_element())
    }

    /// Load the folders inside `folder` in the background.
    pub(super) fn load_subfolders(&mut self, folder: String) {
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let list = library.subfolders(&folder).unwrap_or_default();
            let _ = sender.send(Event::Subfolders(folder, list));
        });
    }

    /// Resolve roots and sample covers off the UI thread, never during a repaint.
    pub(super) fn load_folder_cards(&mut self) {
        self.folder_load += 1;
        let ticket = self.folder_load;
        let (library, sender) = (self.library.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let result = library
                .roots()
                .map(|roots| {
                    roots
                        .into_iter()
                        .map(|root| folder_card(&library, root))
                        .collect()
                })
                .map_err(|e| format!("Couldn’t read your music folders. {e}"));
            let _ = sender.send(Event::FolderCards(ticket, result));
        });
    }

    fn root_of(&self, path: &str) -> Option<String> {
        self.folder_cards
            .as_ref()?
            .iter()
            .map(|root| &root.path)
            .filter(|root| folder_contains(root, path))
            .max_by_key(|root| root.len())
            .cloned()
    }

    /// "Folders › Music › Albums" above a folder, each part clickable.
    pub(super) fn folder_crumbs(&self, folder: &str) -> Vec<(String, Option<Page>)> {
        let mut crumbs = vec![("Folders".to_string(), Some(Page::Folders))];
        let Some(root) = self.root_of(folder) else {
            return crumbs;
        };
        let mut path = root.trim_end_matches(['\\', '/']).to_string();
        crumbs.push((name_of(&path), Some(Page::Folder(path.clone()))));
        let rest = folder[path.len().min(folder.len())..].trim_matches(['\\', '/']);
        let separator = if path.contains('/') && !path.contains('\\') {
            '/'
        } else {
            '\\'
        };
        let parts: Vec<&str> = rest.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            path = format!("{path}{separator}{part}");
            crumbs.push((part.to_string(), Some(Page::Folder(path.clone()))));
        }
        // The folder itself is the page title, so the trail stops at its parent.
        if parts.is_empty() {
            crumbs.pop();
        }
        crumbs
    }

    /// The Folders page: each music folder as a large card.
    pub(super) fn folders_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let roots = self.folder_cards.as_deref().unwrap_or_default();
        let selected = if let Page::Folder(path) = &self.page {
            self.root_of(path)
        } else {
            None
        };
        let rail = matches!(self.page, Page::Folder(_));
        div()
            .id("folders")
            .size_full()
            .overflow_y_scroll()
            .when(!rail, |el| el.track_scroll(&self.page_scroll))
            .pb(self.foot_room())
            .child(
                div()
                    .px_6()
                    .pt_6()
                    .pb_10()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(rail, |el| el.px_3())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .mb_4()
                            .child(display("Folders", if rail { 21. } else { 34. }).flex_1())
                            .when(!rail, |el| {
                                el.child(
                                    super::widgets::small_button(
                                        "roots-refresh",
                                        "Check for changes",
                                    )
                                    .ghost()
                                    .disabled(self.scan.is_some() || self.folder_removing.is_some())
                                    .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                                )
                            })
                            .child(
                                super::widgets::icon_button(
                                    "roots-manage",
                                    "settings",
                                    "Manage folders",
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.settings_tab = 2;
                                        this.settings_scroll.set_offset(point(px(0.), px(0.)));
                                        this.navigate(Page::Settings, window, cx);
                                    },
                                )),
                            )
                            .child(
                                super::widgets::icon_button("roots-add", "plus", "Add folder")
                                    .disabled(self.folder_removing.is_some())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.import_folder(window, cx)
                                    })),
                            ),
                    )
                    .when(self.folder_cards.is_none(), |el| {
                        el.child(meta("Loading folders…", cx))
                    })
                    .when(roots.is_empty() && self.folder_cards.is_some(), |el| {
                        el.child(faint("Add a music folder to browse it here.", cx))
                    })
                    .children(roots.iter().enumerate().map(|(i, card)| {
                        let root = &card.path;
                        let page = Page::Folder(root.trim_end_matches(['\\', '/']).to_string());
                        let menu_page = page.clone();
                        div()
                            .id(("root", i))
                            .h(px(if rail { 64. } else { 110. }))
                            .px_4()
                            .rounded(px(14.))
                            .when(rail, |el| el.px_3().gap_2())
                            .bg(if selected.as_ref() == Some(root) {
                                p.accent_soft
                            } else {
                                p.raised.opacity(0.55)
                            })
                            .border_1()
                            .border_color(p.line_soft)
                            .flex()
                            .items_center()
                            .gap(px(if rail { 8. } else { 14. }))
                            .cursor_pointer()
                            .hover(|s| s.bg(p.raised))
                            .child(if rail || card.art.is_empty() {
                                div()
                                    .flex_none()
                                    .size(px(if rail { 24. } else { 76. }))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(14.))
                                    .when(!rail, |el| el.bg(p.accent_soft))
                                    .child(
                                        glyph("folder")
                                            .size(px(if rail { 21. } else { 32. }))
                                            .text_color(p.accent),
                                    )
                            } else {
                                let edge = if card.art.len() == 4 { 37. } else { 76. };
                                div()
                                    .flex_none()
                                    .size(px(76.))
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(2.))
                                    .overflow_hidden()
                                    .rounded(px(12.))
                                    .children(
                                        card.art.iter().take(if edge == 37. { 4 } else { 1 }).map(
                                            |file| {
                                                super::widgets::cover_rounded(
                                                    Some(file),
                                                    root,
                                                    edge,
                                                    0.,
                                                    cx,
                                                )
                                            },
                                        ),
                                    )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(if rail { 14. } else { 19. }))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(name_of(root)),
                                    )
                                    .child(meta(shown(root).to_string(), cx).truncate())
                                    .when_some(card.songs.filter(|_| !rail), |el, count| {
                                        el.child(
                                            meta(
                                                if count == 1 {
                                                    "1 song".into()
                                                } else {
                                                    format!(
                                                        "{} songs",
                                                        super::widgets::count(count)
                                                    )
                                                },
                                                cx,
                                            )
                                            .text_color(p.accent)
                                            .mt_1(),
                                        )
                                    }),
                            )
                            .children(self.folder_busy_sign(root, cx))
                            .when(!rail, |el| {
                                let target = root.clone();
                                el.when(card.songs.is_some_and(|n| n > 0), |el| {
                                    el.child(
                                        self.round_pill(
                                            ("root-shuffle", i),
                                            "shuffle",
                                            "Shuffle folder",
                                            false,
                                            cx,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let rule = format!(
                                                "path starts with {} shuffle",
                                                needle_core::query::quote(
                                                    &needle_core::folder_playlist::with_separator(
                                                        &target
                                                    )
                                                )
                                            );
                                            this.play_rule(rule, name_of(&target));
                                        })),
                                    )
                                })
                                .child(glyph("chevron-right").size(px(16.)).text_color(p.ink_3))
                            })
                            .tooltip({
                                let path = shown(root).to_string();
                                move |window, cx| {
                                    gpui_component::tooltip::Tooltip::new(path.clone())
                                        .build(window, cx)
                                }
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.navigate(page.clone(), window, cx)
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    this.open_group_menu(menu_page.clone(), event.position, cx)
                                }),
                            )
                    })),
            )
    }

    /// Above a folder's songs: its subfolders as a scrolling row of small covers.
    pub(super) fn folder_strip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let Page::Folder(folder) = &self.page else {
            return None;
        };
        let list: &[Subfolder] = match &self.subfolders {
            Some((path, list)) if path == folder => list,
            _ => return None,
        };
        if list.is_empty() {
            return None;
        }
        let p = pal(cx);
        let tiles: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(i, sub)| {
                let page = Page::Folder(sub.path.clone());
                let menu_page = page.clone();
                div()
                    .id(("subfolder", i))
                    .w(px(120.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .cursor_pointer()
                    .group("subfolder")
                    .child(
                        div()
                            .relative()
                            .rounded(px(8.))
                            .group_hover("subfolder", |s| s.opacity(0.85))
                            .child(cover(sub.artwork.as_deref(), &sub.name, 120., cx))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(6.))
                                    .bottom(px(6.))
                                    .size(px(24.))
                                    .rounded(px(6.))
                                    .bg(p.chrome.opacity(0.85))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(glyph("folder").size(px(14.)).text_color(p.ink)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(sub.name.clone()),
                    )
                    .child(faint(
                        if sub.tracks == 1 {
                            "1 song".to_string()
                        } else {
                            format!("{} songs", super::widgets::count(sub.tracks))
                        },
                        cx,
                    ))
                    .children(self.folder_busy_sign(&sub.path, cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(page.clone(), window, cx)
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.open_group_menu(menu_page.clone(), event.position, cx)
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .id("folder-strip")
                .flex_shrink_0()
                .flex()
                .overflow_x_scroll()
                .sideways_only()
                .pb_4()
                // As wide as its tiles (wider than the window), so it can scroll.
                .child(div().flex_none().px_6().flex().gap_4().children(tiles)),
        )
    }
}

/// "Added 240 songs to “Mix”." with ", 12 were already in it" and ", 3 files are missing" only
/// when not 0.
fn added_line(added: &needle_core::folder_playlist::FolderAdded, name: &str) -> String {
    let songs = |n: usize| {
        if n == 1 {
            "1 song".to_string()
        } else {
            format!("{} songs", super::widgets::count(n))
        }
    };
    let mut line = if added.added == 0 {
        format!("Nothing new for “{name}”")
    } else {
        format!("Added {} to “{name}”", songs(added.added))
    };
    if added.already > 0 {
        line.push_str(&format!(
            ", {} {} already in it",
            super::widgets::count(added.already),
            if added.already == 1 { "was" } else { "were" }
        ));
    }
    if added.missing > 0 {
        line.push_str(&format!(
            ", {} {} missing",
            if added.missing == 1 {
                "1 file".to_string()
            } else {
                format!("{} files", super::widgets::count(added.missing))
            },
            if added.missing == 1 { "is" } else { "are" }
        ));
    }
    line.push('.');
    line
}

/// The core's sentence, ending as a sentence does.
fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

#[cfg(test)]
mod tests {
    use needle_core::folder_playlist::FolderAdded;

    #[test]
    fn roots_end_at_a_directory_boundary() {
        use super::folder_contains;
        assert!(folder_contains("/music/", "/music/album"));
        assert!(folder_contains("/music", "/music"));
        assert!(!folder_contains("/music", "/music-archive/album"));
        assert!(!folder_contains("/aa", "/aé"));
        #[cfg(windows)]
        assert!(folder_contains(r"D:\Music", r"d:\music\artist"));
    }

    #[test]
    fn the_line_says_only_what_is_not_zero() {
        let line = |added, already, missing| {
            super::added_line(
                &FolderAdded {
                    added,
                    already,
                    missing,
                    ..Default::default()
                },
                "Mix",
            )
        };
        assert_eq!(line(240, 0, 0), "Added 240 songs to “Mix”.");
        assert_eq!(
            line(240, 12, 3),
            "Added 240 songs to “Mix”, 12 were already in it, 3 files are missing."
        );
        assert_eq!(
            line(1, 1, 1),
            "Added 1 song to “Mix”, 1 was already in it, 1 file is missing."
        );
    }
}
