//! One menu style for the whole app: icon, label, shortcut hint, and "›" submenus that open
//! in place. Menus work with the mouse and with ↑ ↓ Enter → ← Esc.
use super::{AppView, Page, motion, pal, widgets::glyph};
use gpui::{prelude::*, *};
use gpui_component::ActiveTheme;
use std::rc::Rc;

type Action = Rc<dyn Fn(&mut AppView, &mut Window, &mut Context<AppView>)>;

#[derive(Clone)]
pub enum Entry {
    Item {
        icon: &'static str,
        label: SharedString,
        hint: Option<&'static str>,
        action: Action,
        /// Stay open after choosing (for check lists).
        keep: bool,
    },
    Sub {
        icon: &'static str,
        label: SharedString,
        key: &'static str,
    },
    Label(SharedString),
    Separator,
}
impl Entry {
    pub(super) fn item(
        icon: &'static str,
        label: impl Into<SharedString>,
        hint: Option<&'static str>,
        action: impl Fn(&mut AppView, &mut Window, &mut Context<AppView>) + 'static,
    ) -> Self {
        Self::Item {
            icon,
            label: label.into(),
            hint,
            action: Rc::new(action),
            keep: false,
        }
    }
    /// An item that leaves the menu open, for turning several things on or off.
    pub fn item_keep(
        icon: &'static str,
        label: impl Into<SharedString>,
        hint: Option<&'static str>,
        action: impl Fn(&mut AppView, &mut Window, &mut Context<AppView>) + 'static,
    ) -> Self {
        Self::Item {
            icon,
            label: label.into(),
            hint,
            action: Rc::new(action),
            keep: true,
        }
    }
    fn selectable(&self) -> bool {
        matches!(self, Self::Item { .. } | Self::Sub { .. })
    }
}

pub struct TrackMenu {
    pub position: Point<Pixels>,
    pub index: usize,
    /// The submenu being shown, if any.
    pub sub: Option<&'static str>,
    /// Keyboard highlight among selectable entries.
    pub highlight: Option<usize>,
    /// Changes whenever the menu or submenu opens, to replay the entrance animation.
    pub serial: usize,
    /// A song that is not a row of the list: the one playing, from the player bar.
    pub track: Option<needle_core::model::Track>,
}

impl AppView {
    /// The menu of the song playing, opened by right-clicking it in the player bar.
    pub(super) fn open_playing_menu(
        &mut self,
        track: needle_core::model::Track,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu_serial += 1;
        self.menu = Some(TrackMenu {
            position,
            index: 0,
            sub: None,
            highlight: None,
            serial: self.menu_serial,
            track: Some(track),
        });
        cx.notify();
    }

    /// The choices of the playing video's quality (the big player's More › Video quality).
    pub(super) fn open_quality_menu(
        &mut self,
        track: needle_core::model::Track,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.open_playing_menu(track, position, cx);
        if let Some(menu) = self.menu.as_mut() {
            menu.sub = Some("video-quality");
        }
    }

    /// Entries for the playing song: what makes sense for one song that is already playing.
    fn playing_entries(&self, track: needle_core::model::Track, sub: Option<&str>) -> Vec<Entry> {
        // The big player's More › Video quality (DESIGN part 19).
        if sub == Some("video-quality") {
            return self.quality_entries(&track);
        }
        if sub == Some("playlists") {
            return self
                .playlists
                .iter()
                .filter(|p| super::playlist_saves::takes_songs(p))
                .cloned()
                .map(|playlist| {
                    let (id, song) = (playlist.id.clone(), track.clone());
                    Entry::item("playlist", playlist.name, None, move |this, _, _| {
                        this.add_to_playlist(&id, vec![song.clone()]);
                    })
                })
                .collect();
        }
        let favorite = self
            .tracks
            .iter()
            .find(|t| t.id == track.id)
            .map_or(track.rating, |t| t.rating)
            >= 4;
        let id = track.id.clone();
        let mut entries = vec![Entry::item(
            if favorite { "heart-fill" } else { "heart" },
            if favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            },
            None,
            move |this, _, _| {
                this.set_rating(std::slice::from_ref(&id), if favorite { 0 } else { 5 })
            },
        )];
        if self
            .playlists
            .iter()
            .any(super::playlist_saves::takes_songs)
        {
            entries.push(Entry::Sub {
                icon: "playlist",
                label: "Add to playlist".into(),
                key: "playlists",
            });
        }
        let album = self.album_target(&track);
        let artist = self.artist_target(&track);
        let seed = track.clone();
        entries.extend([
            Entry::Separator,
            Entry::item("albums", "Go to album", None, move |this, window, cx| {
                this.navigate(album.clone(), window, cx)
            }),
            Entry::item("artists", "Go to artist", None, move |this, window, cx| {
                this.navigate(artist.clone(), window, cx)
            }),
        ]);
        entries.extend(super::catalogue_ui::open_in_entry(
            super::catalogue_ui::track_page(&track),
        ));
        entries.extend([
            Entry::item("radio", "Start radio", None, move |this, _, _| {
                this.start_radio(seed.clone())
            }),
            Entry::Separator,
        ]);
        if needle_core::sources::is_stream_only(&track) {
            // A stream-only source's song (Apple Music, some plugins): nothing to keep or save.
        } else if track.is_streamed() {
            let id = track.id.clone();
            let kept = needle_core::sources::is_kept(&track);
            let keep_id = id.clone();
            entries.push(Entry::item(
                if kept { "pin-fill" } else { "pin" },
                if kept {
                    "Stop keeping on this computer"
                } else {
                    "Keep on this computer"
                },
                None,
                move |this, _, _| this.keep_streamed(std::slice::from_ref(&keep_id), !kept),
            ));
            entries.push(Entry::item(
                "import",
                "Save to my music",
                None,
                move |this, _, _| this.save_streamed(std::slice::from_ref(&id)),
            ));
        } else {
            let path = track.file_path().trim_start_matches("\\\\?\\").to_string();
            let copy = path.clone();
            entries.extend([
                Entry::item(
                    "folder",
                    super::files::SHOW_IN_FOLDER,
                    None,
                    move |_, _, _| {
                        super::files::show_file(std::path::Path::new(&path));
                    },
                ),
                Entry::item("copy", "Copy file path", None, move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                }),
            ]);
        }
        entries
    }
    pub(super) fn open_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(track) = self.tracks.get(index)
            && !self.selection.ids.contains(&track.id)
        {
            self.select_single(index, cx);
        }
        self.menu_serial += 1;
        self.menu = Some(TrackMenu {
            position,
            index,
            sub: None,
            highlight: None,
            serial: self.menu_serial,
            track: None,
        });
        cx.notify();
    }

    fn menu_entries(&self, cx: &App) -> Vec<Entry> {
        let Some(menu) = &self.menu else {
            return vec![];
        };
        if let Some(track) = menu.track.clone() {
            return self.playing_entries(track, menu.sub);
        }
        let Some(track) = self.tracks.get(menu.index).cloned() else {
            return vec![];
        };
        let selected = self.selected_tracks();
        let count = selected.len();
        let many = count > 1;
        let index = menu.index;
        match menu.sub {
            Some("playlists") => {
                let mut entries = vec![Entry::item(
                    "plus",
                    "New playlist from selection…",
                    None,
                    |this, window, cx| {
                        let ids = this.selected_tracks().into_iter().map(|t| t.id).collect();
                        this.open_playlist_editor(None, ids, None, window, cx);
                    },
                )];
                let playlists: Vec<_> = self
                    .playlists
                    .iter()
                    .filter(|p| super::playlist_saves::takes_songs(p))
                    .cloned()
                    .collect();
                if !playlists.is_empty() {
                    entries.push(Entry::Separator);
                }
                entries.extend(playlists.into_iter().map(|playlist| {
                    let id = playlist.id.clone();
                    // A playlist on a server or a service shows its source's mark.
                    let icon = super::marks::playlist_source(&playlist)
                        .map(|s| super::marks::mark_icon(&s))
                        .unwrap_or("playlist");
                    Entry::item(icon, playlist.name, None, move |this, _, _| {
                        let selected = this.selected_tracks();
                        this.add_to_playlist(&id, selected);
                    })
                }));
                entries
            }
            Some("plugins") => self
                .plugins
                .commands()
                .into_iter()
                .filter(|c| c.for_tracks)
                .map(|command| {
                    let (plugin, id) = (command.plugin.clone(), command.id.clone());
                    Entry::item("plugin", command.title, None, move |this, _, _| {
                        let ids = this.selected_tracks().into_iter().map(|t| t.id).collect();
                        this.run_plugin_command(plugin.clone(), id.clone(), ids);
                    })
                })
                .collect(),
            // A source's album or playlist: its songs are not in the library yet.
            _ if matches!(self.page, Page::Catalogue { .. })
                || (!selected.is_empty()
                    && self
                        .catalogue_songs_of(
                            &selected.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
                        )
                        .len()
                        == selected.len()) =>
            {
                self.catalogue_menu(index, &selected)
            }
            _ => {
                let favorite = selected.iter().all(|t| t.rating >= 4);
                let mut entries = vec![
                    Entry::item(
                        "play",
                        if many {
                            format!("Play {count} tracks")
                        } else {
                            "Play".into()
                        },
                        Some("Enter"),
                        move |this, _, cx| {
                            let selected = this.selected_tracks();
                            if selected.len() > 1 {
                                let reason = this.reason(cx);
                                this.play_tracks(selected, &reason);
                            } else {
                                this.play_view(index, false, cx);
                            }
                        },
                    ),
                    Entry::item(
                        "next",
                        if many {
                            format!("Play {count} next")
                        } else {
                            "Play next".into()
                        },
                        Some("Shift+Enter"),
                        |this, _, _| {
                            let selected = this.selected_tracks();
                            this.play_next(selected);
                        },
                    ),
                    Entry::item(
                        "queue",
                        if many {
                            format!("Add {count} to queue")
                        } else {
                            "Add to queue".into()
                        },
                        Some("Ctrl+Enter"),
                        |this, _, _| {
                            let selected = this.selected_tracks();
                            this.enqueue(selected);
                        },
                    ),
                    Entry::Separator,
                    Entry::item(
                        if favorite { "heart-fill" } else { "heart" },
                        if favorite {
                            "Remove from favorites"
                        } else {
                            "Add to favorites"
                        },
                        Some("Ctrl+D"),
                        move |this, _, _| {
                            let ids: Vec<String> =
                                this.selected_tracks().into_iter().map(|t| t.id).collect();
                            this.set_rating(&ids, if favorite { 0 } else { 5 });
                        },
                    ),
                    Entry::Sub {
                        icon: "playlist",
                        label: "Add to playlist".into(),
                        key: "playlists",
                    },
                ];
                if self.arrangeable_playlist(cx).is_some() {
                    entries.push(Entry::item(
                        "close",
                        if many {
                            format!("Remove {count} from this playlist")
                        } else {
                            "Remove from this playlist".into()
                        },
                        None,
                        |this, _, cx| this.remove_from_playlist(cx),
                    ));
                }
                if self.plugins.commands().iter().any(|c| c.for_tracks) {
                    entries.push(Entry::Sub {
                        icon: "plugin",
                        label: "Plugins".into(),
                        key: "plugins",
                    });
                }
                // Songs a stream-only source plays (Apple Music) cannot be kept or saved: the
                // rows are left out, not greyed.
                let streamed: Vec<String> = selected
                    .iter()
                    .filter(|t| t.is_streamed() && !needle_core::sources::is_stream_only(t))
                    .map(|t| t.id.clone())
                    .collect();
                if !streamed.is_empty() {
                    let label = if streamed.len() == 1 {
                        "Save to my music".to_string()
                    } else {
                        format!("Save {} to my music", streamed.len())
                    };
                    let all_kept = selected
                        .iter()
                        .filter(|t| t.is_streamed() && !needle_core::sources::is_stream_only(t))
                        .all(needle_core::sources::is_kept);
                    let keep_ids = streamed.clone();
                    entries.extend([
                        Entry::Separator,
                        Entry::item(
                            if all_kept { "pin-fill" } else { "pin" },
                            if all_kept {
                                "Stop keeping on this computer"
                            } else {
                                "Keep on this computer"
                            },
                            None,
                            move |this, _, _| this.keep_streamed(&keep_ids, !all_kept),
                        ),
                        Entry::item("import", label, None, move |this, _, _| {
                            this.save_streamed(&streamed)
                        }),
                    ]);
                }
                if !many && track.is_streamed() {
                    // A song on a music server: no file here to edit, split, or show.
                    let album = self.album_target(&track);
                    let artist = self.artist_target(&track);
                    entries.extend([
                        Entry::Separator,
                        Entry::item("albums", "Go to album", None, move |this, window, cx| {
                            this.navigate(album.clone(), window, cx)
                        }),
                        Entry::item("artists", "Go to artist", None, move |this, window, cx| {
                            this.navigate(artist.clone(), window, cx)
                        }),
                    ]);
                    entries.extend(super::catalogue_ui::open_in_entry(
                        super::catalogue_ui::track_page(&track),
                    ));
                    entries.extend([
                        match track.source().filter(|(s, _)| self.source_has_radio(s)) {
                            // A catalogue source's song: the source's own radio.
                            Some((source, id)) => {
                                let (source, name) = (source.to_string(), track.title.clone());
                                Entry::item("radio", "Start radio", None, move |this, _, _| {
                                    this.catalogue_radio(source.clone(), id.clone(), name.clone())
                                })
                            }
                            None => Entry::item("radio", "Start radio", None, {
                                let seed = track.clone();
                                move |this, _, _| this.start_radio(seed.clone())
                            }),
                        },
                    ]);
                } else if !many {
                    let album = self.album_target(&track);
                    let artist = self.artist_target(&track);
                    let stem_track = track.clone();
                    let path = track.file_path().trim_start_matches("\\\\?\\").to_string();
                    let copy = path.clone();
                    entries.extend([
                        Entry::Separator,
                        Entry::item("albums", "Go to album", None, move |this, window, cx| {
                            this.navigate(album.clone(), window, cx)
                        }),
                        Entry::item("artists", "Go to artist", None, move |this, window, cx| {
                            this.navigate(artist.clone(), window, cx)
                        }),
                        Entry::item(
                            "edit",
                            "Edit tags…",
                            Some("Ctrl+E"),
                            |this, window, cx| this.edit_tags(window, cx),
                        ),
                        Entry::item("radio", "Start radio", None, {
                            let seed = track.clone();
                            move |this, _, _| this.start_radio(seed.clone())
                        }),
                        Entry::item("stems", "Split into stems", None, move |this, _, cx| {
                            this.settings.show_inspector = true;
                            this.panel = super::Panel::Details;
                            this.separate(stem_track.clone(), cx);
                        }),
                        Entry::Separator,
                        Entry::item(
                            "folder",
                            super::files::SHOW_IN_FOLDER,
                            None,
                            move |_, _, _| {
                                super::files::show_file(std::path::Path::new(&path));
                            },
                        ),
                        Entry::item("copy", "Copy file path", None, move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                        }),
                    ]);
                } else {
                    entries.extend([
                        Entry::Separator,
                        Entry::Label(format!("{count} tracks selected").into()),
                    ]);
                }
                entries
            }
        }
    }

    fn close_context_menus(&mut self) {
        self.menu = None;
        self.playlist_menu = None;
        self.group_menu = None;
        self.collections_menu = None;
        self.player_menu = None;
        self.header_menu = None;
    }

    /// Listen over the page, below the deferred menus. A list can consume
    /// scroll before it bubbles to a parent. This sibling sees it first and
    /// leaves it for the list. The menus occlude it, so they can scroll too.
    pub(super) fn menu_scroll_listener(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let open = self.menu.is_some()
            || self.playlist_menu.is_some()
            || self.group_menu.is_some()
            || self.collections_menu.is_some()
            || self.player_menu.is_some()
            || self.header_menu.is_some()
            || self.pick_menu.is_some()
            || self.blend_menu.is_some()
            || self.speaker_menu.is_some()
            || self.year.menu.is_some();
        open.then(|| {
            div()
                .absolute()
                .inset_0()
                .on_scroll_wheel(cx.listener(|this, _, _, cx| {
                    this.close_context_menus();
                    this.pick_menu = None;
                    this.blend_menu = None;
                    this.speaker_menu = None;
                    this.year.menu = None;
                    cx.notify();
                }))
        })
    }

    fn activate(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        match entry {
            Entry::Item { action, keep, .. } => {
                if !keep {
                    self.close_context_menus();
                }
                action(self, window, cx);
            }
            Entry::Sub { key, .. } => {
                self.menu_serial += 1;
                if let Some(menu) = self.menu.as_mut() {
                    menu.sub = Some(key);
                    menu.highlight = Some(0);
                    menu.serial = self.menu_serial;
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Keyboard handling while a menu is open. Returns false when no menu is open.
    pub(super) fn menu_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.menu.is_none() {
            return false;
        }
        let entries = self.menu_entries(cx);
        let selectable: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.selectable())
            .map(|(i, _)| i)
            .collect();
        let Some(menu) = self.menu.as_mut() else {
            return false;
        };
        let n = selectable.len();
        match key {
            "down" if n > 0 => menu.highlight = Some(menu.highlight.map_or(0, |h| (h + 1) % n)),
            "up" if n > 0 => {
                menu.highlight = Some(menu.highlight.map_or(n - 1, |h| (h + n - 1) % n))
            }
            "left" if menu.sub.is_some() => {
                menu.sub = None;
                menu.highlight = Some(0);
            }
            "enter" | "right" => {
                if let Some(entry) = menu
                    .highlight
                    .and_then(|h| selectable.get(h))
                    .map(|i| entries[*i].clone())
                    && (key == "enter" || matches!(entry, Entry::Sub { .. }))
                {
                    self.activate(entry, window, cx);
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }

    /// The rows of a menu, in the one menu style: icon, label, shortcut hint, and "›".
    pub(super) fn menu_rows(
        entries: &[Entry],
        highlight: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = pal(cx);
        let mut position_in_selectable = 0usize;
        entries
            .iter()
            .enumerate()
            .map(|(i, entry)| match entry {
                Entry::Separator => div().my_1().mx_1().h(px(1.)).bg(p.line).into_any_element(),
                Entry::Label(text) => div()
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(p.ink_3)
                    .child(text.clone())
                    .into_any_element(),
                entry => {
                    let (icon, label, hint, sub) = match entry {
                        Entry::Item {
                            icon, label, hint, ..
                        } => (*icon, label.clone(), *hint, false),
                        Entry::Sub { icon, label, .. } => (*icon, label.clone(), None, true),
                        _ => unreachable!(),
                    };
                    let active = highlight == Some(position_in_selectable);
                    position_in_selectable += 1;
                    let entry = entry.clone();
                    div()
                        .id(("menu-row", i))
                        .h(px(30.))
                        .px_2()
                        .rounded(px(super::glass::ROW_IN_PANE))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_size(px(13.))
                        .when(active, |el| el.bg(super::glass::active_fill(&p)))
                        .map(|el| super::glass::hover_row(el, super::glass::ROW_IN_PANE, cx))
                        .child(glyph(icon).size(px(15.)).text_color(if active {
                            p.ink
                        } else {
                            p.ink_2
                        }))
                        .child(div().flex_1().truncate().child(label))
                        .when_some(hint, |el, hint| {
                            el.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.ink_3)
                                    .child(super::widgets::keys(hint)),
                            )
                        })
                        .when(sub, |el| {
                            el.child(glyph("chevron-right").size(px(14.)).text_color(p.ink_3))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.activate(entry.clone(), window, cx)
                        }))
                        .into_any_element()
                }
            })
            .collect()
    }

    /// Keep the Back button in place while scrolling through playlists.
    fn submenu_rows(rows: Vec<AnyElement>, window: &Window) -> impl IntoElement {
        div()
            .id("submenu-rows")
            .max_h((window.viewport_size().height - px(84.)).max(px(60.)))
            .overflow_y_scroll()
            .child(div().flex().flex_col().children(rows))
    }

    pub(super) fn track_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let menu = self.menu.as_ref()?;
        if menu.track.is_none() {
            self.tracks.get(menu.index)?;
        }
        let p = pal(cx);
        let entries = self.menu_entries(cx);
        let highlight = menu.highlight;
        let rows = Self::menu_rows(&entries, highlight, cx);
        let title = match menu.sub {
            Some("playlists") => Some("Add to playlist"),
            Some("plugins") => Some("Plugins"),
            _ => None,
        };
        let body = div()
            .id("track-menu")
            .occlude()
            .w(px(252.))
            .p_1()
            .map(|el| super::glass::pane(el, 9., 14., cx.theme().popover, cx))
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .when_some(title, |el, title| {
                el.child(
                    div()
                        .id("menu-back")
                        .h(px(30.))
                        .px_2()
                        .rounded(px(super::glass::ROW_IN_PANE))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .map(|el| super::glass::hover_row(el, super::glass::ROW_IN_PANE, cx))
                        .child(glyph("chevron-left").size(px(14.)).text_color(p.ink_2))
                        .child(title)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(menu) = this.menu.as_mut() {
                                menu.sub = None;
                                menu.highlight = None;
                            }
                            cx.notify();
                        })),
                )
                .child(div().my_1().mx_1().h(px(1.)).bg(p.line))
            })
            .map(|el| {
                if title.is_some() {
                    el.child(Self::submenu_rows(rows, window))
                } else {
                    el.children(rows)
                }
            });
        let body = motion::fade(body, ("menu-in", menu.serial), 140, cx, |el, f, m| {
            el.opacity(f).mt(px(6. * (1. - m)))
        });
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2),
        )
    }
}

/// The right-click menu of a playlist in the sidebar.
pub struct PlaylistMenu {
    pub position: Point<Pixels>,
    pub id: String,
    pub serial: usize,
    /// Delete was chosen once; the next choice deletes.
    pub confirm: bool,
}

impl AppView {
    pub(super) fn open_playlist_menu(
        &mut self,
        id: String,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.menu_serial += 1;
        self.playlist_menu = Some(PlaylistMenu {
            position,
            id,
            serial: self.menu_serial,
            confirm: false,
        });
        cx.notify();
    }

    /// Play a playlist's songs (a smart playlist's current matches), loaded in the background.
    pub(super) fn play_playlist(
        &mut self,
        playlist: needle_core::model::Playlist,
        shuffle: bool,
        next: bool,
    ) {
        let library = self.library.clone();
        let sender = self.sender.clone();
        let host = self.plugins.clone();
        // An account playlist whose songs wait: busy (its page says "Loading songs…") while
        // the core reads them first.
        let waiting = playlist.server.as_ref().is_some_and(|s| s.songs_waiting);
        if waiting {
            if !self.playlists_reading.insert(playlist.id.clone()) {
                return;
            }
            self.notify(format!("Loading the songs of “{}”…", playlist.name));
        }
        std::thread::spawn(move || {
            // The core's one way to play a Needle playlist: it reads a waiting one first.
            let read = host.playlist_tracks_now(&library, &playlist.id);
            if waiting {
                let _ = sender.send(super::Event::PlaylistRead(
                    playlist.id.clone(),
                    read.as_ref().map(|_| ()).map_err(|e| format!("{e:#}")),
                ));
            }
            let event = match read {
                Ok(mut tracks) => {
                    if shuffle {
                        use rand::seq::SliceRandom;
                        tracks.shuffle(&mut rand::thread_rng());
                    }
                    let reason = format!("From the playlist {}", playlist.name);
                    let items: Vec<_> = tracks
                        .into_iter()
                        .map(|track| needle_core::audio::QueueItem {
                            track,
                            reason: reason.clone(),
                        })
                        .collect();
                    if next {
                        super::Event::Enqueue(
                            items,
                            format!("Added {} to the queue.", playlist.name),
                        )
                    } else {
                        super::Event::Play(items, None)
                    }
                }
                Err(e) => super::Event::Error(format!("{e:#}")),
            };
            let _ = sender.send(event);
        });
    }

    fn playlist_menu_entries(&self) -> Vec<Entry> {
        let Some(menu) = &self.playlist_menu else {
            return vec![];
        };
        let Some(playlist) = self.playlists.iter().find(|p| p.id == menu.id).cloned() else {
            return vec![];
        };
        let smart = playlist.query.is_some();
        // Its service lets nothing but adding songs (Apple Music): as a read-only one here.
        let locked = super::playlist_saves::refuses(
            &playlist,
            needle_core::catalogue::Change::RenamePlaylist,
        );
        let read_only = super::playlist_saves::read_only(&playlist) || locked.is_some();
        let (play, shuffle, queue, open, export, delete) = (
            playlist.clone(),
            playlist.clone(),
            playlist.clone(),
            playlist.clone(),
            playlist.clone(),
            playlist.clone(),
        );
        let confirm = menu.confirm;
        let position = menu.position;
        let mut entries = vec![
            Entry::item("play", "Play", None, move |this, _, _| {
                this.play_playlist(play.clone(), false, false)
            }),
            Entry::item("shuffle", "Shuffle", None, move |this, _, _| {
                this.play_playlist(shuffle.clone(), true, false)
            }),
            Entry::item("queue", "Add to queue", None, move |this, _, _| {
                this.play_playlist(queue.clone(), false, true)
            }),
        ];
        // A Home pin is local even for a read-only playlist on a server.
        let id = playlist.id.clone();
        let pinned = self.home_pins.contains(&id);
        entries.push(Entry::item(
            if pinned { "pin-fill" } else { "pin" },
            if pinned {
                "Unpin from Home"
            } else {
                "Pin to Home"
            },
            None,
            move |this, _, cx| {
                this.toggle_home_pin(&id, cx);
            },
        ));
        // Read-only on its server: it is not renamed, changed, or deleted here.
        if read_only {
            entries.push(Entry::Separator);
            if let Some(line) = locked.clone() {
                entries.push(Entry::Label(line.into()));
            }
            entries.push(Entry::item(
                "external",
                "Export as M3U8…",
                None,
                move |this, _, cx| {
                    if !this.can_pick(cx) {
                        return;
                    }
                    let library = this.library.clone();
                    let playlist = export.clone();
                    this.background(move || {
                        let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("{}.m3u8", playlist.name))
                            .save_file()
                        else {
                            return Ok(String::new());
                        };
                        library.export_playlist(&playlist, &path)?;
                        Ok("Playlist exported.".into())
                    });
                },
            ));
            return entries;
        }
        entries.extend([
            Entry::Separator,
            Entry::item(
                "edit",
                if smart {
                    "Edit playlist or rules…"
                } else {
                    "Edit playlist…"
                },
                None,
                move |this, window, cx| {
                    this.open_playlist_editor(Some(open.clone()), vec![], None, window, cx);
                },
            ),
            Entry::item("external", "Export as M3U8…", None, move |this, _, cx| {
                if !this.can_pick(cx) {
                    return;
                }
                let library = this.library.clone();
                let playlist = export.clone();
                this.background(move || {
                    let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{}.m3u8", playlist.name))
                        .save_file()
                    else {
                        return Ok(String::new());
                    };
                    library.export_playlist(&playlist, &path)?;
                    Ok("Playlist exported.".into())
                });
            }),
            Entry::Separator,
            Entry::item(
                "trash",
                if confirm && playlist.server.is_some() {
                    "Delete here and on the server"
                } else if confirm {
                    "Click again to delete"
                } else {
                    "Delete playlist"
                },
                None,
                move |this, window, cx| {
                    if !confirm {
                        // Keep the menu open and ask once more.
                        this.menu_serial += 1;
                        this.playlist_menu = Some(PlaylistMenu {
                            position,
                            id: delete.id.clone(),
                            serial: this.menu_serial,
                            confirm: true,
                        });
                        return;
                    }
                    this.delete_playlist_later(
                        delete.id.clone(),
                        delete.server.is_some(),
                        Page::Home,
                        window,
                        cx,
                    );
                },
            ),
        ]);
        entries
    }

    pub(super) fn playlist_menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let menu = self.playlist_menu.as_ref()?;
        let entries = self.playlist_menu_entries();
        if entries.is_empty() {
            return None;
        }
        let rows = Self::menu_rows(&entries, None, cx);
        // The server playlist's confirm line is longer than the others.
        let wide = menu.confirm
            && self
                .playlists
                .iter()
                .any(|p| p.id == menu.id && p.server.is_some());
        let body = div()
            .id("playlist-menu")
            .occlude()
            .w(px(if wide { 240. } else { 220. }))
            .p_1()
            .map(|el| super::glass::pane(el, 9., 14., cx.theme().popover, cx))
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.playlist_menu = None;
                cx.notify();
            }))
            .children(rows);
        let body = motion::fade(
            body,
            ("playlist-menu-in", menu.serial),
            140,
            cx,
            |el, f, m| el.opacity(f).mt(px(6. * (1. - m))),
        );
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2),
        )
    }
}

/// The right-click menu of an album or an artist, wherever its cover or name shows.
pub struct GroupMenu {
    pub position: Point<Pixels>,
    pub page: Page,
    pub serial: usize,
    /// The list of playlists to add to shows instead.
    pub playlists: bool,
    /// An artist's: the joined credit they are a part of, as the artist list splits it.
    pub joined: Option<String>,
    /// Opened by "…" on the artist's own page: Blend and Pictures, no "Open artist".
    pub from_artist_page: bool,
}

impl AppView {
    /// Opens the menu of an album's or an artist's music; other pages have none.
    pub(super) fn open_group_menu(
        &mut self,
        page: Page,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(page, Page::Album { .. } | Page::Artist(_) | Page::Folder(_)) {
            return;
        }
        self.menu = None;
        self.playlist_menu = None;
        self.menu_serial += 1;
        let joined = match &page {
            Page::Artist(name) => self.joined_credit_of(name),
            _ => None,
        };
        self.group_menu = Some(GroupMenu {
            position,
            page,
            serial: self.menu_serial,
            playlists: false,
            joined,
            from_artist_page: false,
        });
        cx.notify();
    }

    /// The songs of an album or artist, in the order its page shows them.
    fn group_tracks(&self, page: &Page) -> Vec<needle_core::model::Track> {
        self.library
            .search_page(&page.base(), 0, super::PLAY_LIMIT)
            .map(|p| p.tracks)
            .unwrap_or_default()
    }

    fn group_menu_entries(&self) -> Vec<Entry> {
        let Some(menu) = &self.group_menu else {
            return vec![];
        };
        let page = menu.page.clone();
        // A folder: every song in it and its own folders, into one playlist (the core's rules).
        if let (Page::Folder(path), true) = (&page, menu.playlists) {
            let mut entries: Vec<Entry> = self
                .playlists
                .iter()
                .filter(|p| super::playlist_saves::takes_songs(p))
                .cloned()
                .map(|playlist| {
                    let path = path.clone();
                    Entry::item(
                        "playlist",
                        playlist.name.clone(),
                        None,
                        move |this, _, _| {
                            this.add_folder_to_playlist(&path, &playlist.id, &playlist.name)
                        },
                    )
                })
                .collect();
            let path = path.clone();
            entries.push(Entry::Separator);
            entries.push(Entry::item(
                "plus",
                "New playlist…",
                None,
                move |this, window, cx| this.open_folder_playlist_editor(&path, window, cx),
            ));
            return entries;
        }
        if menu.playlists {
            return self
                .playlists
                .iter()
                .filter(|p| super::playlist_saves::takes_songs(p))
                .cloned()
                .map(|playlist| {
                    let (id, page) = (playlist.id.clone(), page.clone());
                    Entry::item("playlist", playlist.name, None, move |this, _, _| {
                        let tracks = this.group_tracks(&page);
                        this.add_to_playlist(&id, tracks);
                    })
                })
                .collect();
        }
        let reason = match &page {
            Page::Album { album, .. } => format!("From the album {album}"),
            Page::Artist(name) => format!("From {name}"),
            Page::Folder(path) => format!("From the folder {}", super::folders::name_of(path)),
            _ => "From your library".into(),
        };
        let (play, shuffle, next, queue) = (page.clone(), page.clone(), page.clone(), page.clone());
        let shuffled = reason.clone();
        let mut entries = vec![
            Entry::item("play", "Play", None, move |this, _, _| {
                let tracks = this.group_tracks(&play);
                this.play_tracks(tracks, &reason);
            }),
            Entry::item("shuffle", "Shuffle", None, move |this, _, _| {
                use rand::seq::SliceRandom;
                let mut tracks = this.group_tracks(&shuffle);
                tracks.shuffle(&mut rand::thread_rng());
                this.play_tracks(tracks, &shuffled);
            }),
            Entry::item("next", "Play next", None, move |this, _, _| {
                let tracks = this.group_tracks(&next);
                this.play_next(tracks);
            }),
            Entry::item("queue", "Add to queue", None, move |this, _, _| {
                let tracks = this.group_tracks(&queue);
                this.enqueue(tracks);
            }),
        ];
        if matches!(page, Page::Folder(_))
            || self
                .playlists
                .iter()
                .any(super::playlist_saves::takes_songs)
        {
            entries.push(Entry::item_keep(
                "playlist",
                "Add to playlist…",
                None,
                |this, _, _| {
                    this.menu_serial += 1;
                    let serial = this.menu_serial;
                    if let Some(menu) = this.group_menu.as_mut() {
                        menu.playlists = true;
                        menu.serial = serial;
                    }
                },
            ));
        }
        if let Page::Folder(path) = &page {
            let (path, open) = (path.clone(), page.clone());
            entries.push(Entry::item(
                "plus",
                "New playlist from this folder",
                None,
                move |this, window, cx| this.open_folder_playlist_editor(&path, window, cx),
            ));
            entries.push(Entry::Separator);
            entries.push(Entry::item(
                "folder",
                "Open folder",
                None,
                move |this, window, cx| this.navigate(open.clone(), window, cx),
            ));
            return entries;
        }
        entries.push(Entry::Separator);
        let open = page.clone();
        match &page {
            Page::Album { artist, .. } => {
                let artist = Page::Artist(artist.clone());
                entries.extend([
                    Entry::item("albums", "Open album", None, move |this, window, cx| {
                        this.navigate(open.clone(), window, cx)
                    }),
                    Entry::item("artists", "Go to artist", None, move |this, window, cx| {
                        this.navigate(artist.clone(), window, cx)
                    }),
                ]);
            }
            Page::Artist(name) if menu.from_artist_page => {
                let (blend, position) = (name.clone(), menu.position);
                entries.push(Entry::item(
                    "blend",
                    "Blend with another artist…",
                    None,
                    move |this, _, cx| this.open_blend_menu(blend.clone(), position, cx),
                ));
                let editing = self.artist_view.editing;
                entries.push(Entry::item(
                    "edit",
                    if editing {
                        "Done with pictures"
                    } else {
                        "Change pictures…"
                    },
                    None,
                    |this, _, cx| {
                        this.artist_view.editing = !this.artist_view.editing;
                        this.artist_view.choices = None;
                        cx.notify();
                    },
                ));
            }
            _ => entries.push(Entry::item(
                "artists",
                "Open artist",
                None,
                move |this, window, cx| this.navigate(open.clone(), window, cx),
            )),
        }
        if let Page::Artist(name) = &page {
            entries.extend(self.credit_entries(name, menu.joined.as_deref()));
        }
        entries
    }

    /// The one row (and its way back) that says how a joined credit counts: "Split into
    /// separate artists" for a name of several kept as one, "This is one artist: <name>" for
    /// a part of a split one, "Let Needle decide" to take a choice back. None elsewhere.
    fn credit_entries(&self, name: &str, joined: Option<&str>) -> Vec<Entry> {
        use needle_core::artists::CreditChoice;
        let set = |who: String, choice: Option<CreditChoice>| {
            move |this: &mut AppView, _: &mut Window, cx: &mut Context<AppView>| match this
                .library
                .set_artist_credit_choice(&who, choice)
            {
                Ok(()) => this.refresh(cx),
                Err(error) => this.fail(format!("{error:#}")),
            }
        };
        let mut rows = vec![];
        if let Some(joined) = joined {
            let chosen = self.library.artist_credit_choice(joined);
            rows.push(Entry::item(
                "artists",
                format!("This is one artist: {joined}"),
                None,
                set(joined.to_string(), Some(CreditChoice::One)),
            ));
            if chosen.is_some() {
                rows.push(Entry::item(
                    "undo",
                    "Let Needle decide",
                    None,
                    set(joined.to_string(), None),
                ));
            }
        } else if super::lists::looks_joined(name) {
            let chosen = self.library.artist_credit_choice(name);
            rows.push(Entry::item(
                "blend",
                "Split into separate artists",
                None,
                set(name.to_string(), Some(CreditChoice::Separate)),
            ));
            if chosen.is_some() {
                rows.push(Entry::item(
                    "undo",
                    "Let Needle decide",
                    None,
                    set(name.to_string(), None),
                ));
            }
        }
        if rows.is_empty() {
            return rows;
        }
        let mut out = vec![Entry::Separator];
        out.extend(rows);
        out
    }

    pub(super) fn group_menu_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let menu = self.group_menu.as_ref()?;
        let p = pal(cx);
        let entries = self.group_menu_entries();
        let rows = Self::menu_rows(&entries, None, cx);
        let body = div()
            .id("group-menu")
            .occlude()
            .w(px(220.))
            .p_1()
            .map(|el| super::glass::pane(el, 9., 14., cx.theme().popover, cx))
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.group_menu = None;
                cx.notify();
            }))
            .when(menu.playlists, |el| {
                el.child(
                    div()
                        .id("group-menu-back")
                        .h(px(30.))
                        .px_2()
                        .rounded(px(super::glass::ROW_IN_PANE))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .map(|el| super::glass::hover_row(el, super::glass::ROW_IN_PANE, cx))
                        .child(glyph("chevron-left").size(px(14.)).text_color(p.ink_2))
                        .child("Add to playlist")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(menu) = this.group_menu.as_mut() {
                                menu.playlists = false;
                            }
                            cx.notify();
                        })),
                )
                .child(div().my_1().mx_1().h(px(1.)).bg(p.line))
            })
            .map(|el| {
                if menu.playlists {
                    el.child(Self::submenu_rows(rows, window))
                } else {
                    el.children(rows)
                }
            });
        let body = motion::fade(body, ("group-menu-in", menu.serial), 140, cx, |el, f, m| {
            el.opacity(f).mt(px(6. * (1. - m)))
        });
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2),
        )
    }
}

impl AppView {
    /// The + beside Collections: a list of collections to add to the sidebar or take away.
    pub(super) fn open_collections_menu(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.menu_serial += 1;
        self.collections_menu = Some((position, self.menu_serial, false));
        cx.notify();
    }

    pub(super) fn open_library_tools(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = None;
        self.menu_serial += 1;
        self.collections_menu = Some((position, self.menu_serial, true));
        cx.notify();
    }

    fn collections_menu_entries(&self) -> Vec<Entry> {
        if let Some((_, _, true)) = self.collections_menu {
            return vec![
                Entry::item("folder", "Add music folder", None, |this, window, cx| {
                    this.import_folder(window, cx)
                }),
                Entry::item("import", "Import", None, |this, window, cx| {
                    this.navigate(Page::Import, window, cx)
                }),
                Entry::item("wrench", "Fix my library", None, |this, window, cx| {
                    this.navigate(Page::Doctor, window, cx)
                }),
            ];
        }
        let shown = &self.settings.layout.collections;
        let mut entries = vec![Entry::Label("Show in the sidebar".into())];
        entries.extend(super::MORE_COLLECTIONS.iter().map(|&(key, name, icon, _)| {
            let on = shown.iter().any(|k| k == key);
            Entry::item_keep(
                if on { "check" } else { icon },
                name,
                None,
                move |this, _, _| {
                    let list = &mut this.settings.layout.collections;
                    if on {
                        list.retain(|k| k != key);
                    } else {
                        list.push(key.to_string());
                    }
                    this.persist_settings();
                },
            )
        }));
        entries
    }

    pub(super) fn collections_menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (position, serial, _) = self.collections_menu?;
        let entries = self.collections_menu_entries();
        let rows = Self::menu_rows(&entries, None, cx);
        let body = div()
            .id("collections-menu")
            .occlude()
            .w(px(220.))
            .p_1()
            .map(|el| super::glass::pane(el, 9., 14., cx.theme().popover, cx))
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.collections_menu = None;
                cx.notify();
            }))
            .children(rows);
        let body = motion::fade(
            body,
            ("collections-menu-in", serial),
            140,
            cx,
            |el, f, m| el.opacity(f).mt(px(6. * (1. - m))),
        );
        Some(
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2),
        )
    }
}

/// The SF Symbol for one of Needle's icons in a system menu.
fn symbol(icon: &str) -> Option<&'static str> {
    Some(match icon {
        "play" => "play.fill",
        "next" => "text.line.first.and.arrowtriangle.forward",
        "queue" => "text.append",
        "heart" => "heart",
        "heart-fill" => "heart.fill",
        "playlist" => "music.note.list",
        "plus" => "plus",
        "plugin" => "puzzlepiece.extension",
        "close" => "xmark",
        "pin" => "pin",
        "pin-fill" => "pin.fill",
        "import" => "square.and.arrow.down",
        "albums" => "square.stack",
        "artists" => "music.mic",
        "radio" => "dot.radiowaves.left.and.right",
        "edit" => "pencil",
        "stems" => "waveform",
        "folder" => "folder",
        "copy" => "doc.on.doc",
        "shuffle" => "shuffle",
        "external" => "square.and.arrow.up",
        "trash" => "trash",
        "star" => "star",
        "history" => "clock.arrow.circlepath",
        "recent" => "clock",
        "songs" => "music.note",
        _ => return None,
    })
}

/// Needle's menu entries as system menu items; each item's action is kept by its path.
fn native_items(
    entries: &[Entry],
    subs: &[(&'static str, Vec<Entry>)],
    path: &mut Vec<usize>,
    actions: &mut Vec<(Vec<usize>, Action)>,
) -> Vec<gpui::NativeMenuItem> {
    let mut items = vec![];
    for (i, entry) in entries.iter().enumerate() {
        path.push(i);
        items.push(match entry {
            Entry::Separator => gpui::NativeMenuItem {
                separator: true,
                ..Default::default()
            },
            Entry::Label(text) => gpui::NativeMenuItem {
                label: text.clone(),
                header: true,
                ..Default::default()
            },
            Entry::Item {
                icon,
                label,
                action,
                ..
            } => {
                actions.push((path.clone(), action.clone()));
                gpui::NativeMenuItem {
                    label: label.clone(),
                    symbol: symbol(icon).map(Into::into),
                    enabled: true,
                    checked: *icon == "check",
                    ..Default::default()
                }
            }
            Entry::Sub { icon, label, key } => {
                let inner = subs
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, e)| native_items(e, subs, path, actions))
                    .unwrap_or_default();
                gpui::NativeMenuItem {
                    label: label.clone(),
                    symbol: symbol(icon).map(Into::into),
                    enabled: !inner.is_empty(),
                    submenu: inner,
                    ..Default::default()
                }
            }
        });
        path.pop();
    }
    items
}

impl AppView {
    /// macOS: a menu opened since the last frame shows as the system's own menu instead of
    /// Needle's (its choice runs the same action). The blend and speaker menus, which fill in
    /// while open, stay Needle's own.
    pub(super) fn show_native_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(target_os = "macos") {
            return;
        }
        if let Some(menu) = self.menu.as_ref() {
            let position = menu.position;
            let root = self.menu_entries(cx);
            let mut subs = vec![];
            for key in ["playlists", "plugins"] {
                if let Some(menu) = self.menu.as_mut() {
                    menu.sub = Some(key);
                }
                subs.push((key, self.menu_entries(cx)));
            }
            self.menu = None;
            self.native_menu(position, root, subs, window, cx);
        } else if let Some(menu) = self.playlist_menu.as_ref() {
            let position = menu.position;
            let root = self.playlist_menu_entries();
            self.playlist_menu = None;
            self.native_menu(position, root, vec![], window, cx);
        } else if let Some(menu) = self.group_menu.as_ref() {
            let position = menu.position;
            // "Add to playlist…" opens a submenu of the playlists.
            let root: Vec<Entry> = self
                .group_menu_entries()
                .into_iter()
                .map(|entry| match entry {
                    Entry::Item { label, .. } if label.as_ref() == "Add to playlist…" => {
                        Entry::Sub {
                            icon: "playlist",
                            label: "Add to playlist".into(),
                            key: "playlists",
                        }
                    }
                    entry => entry,
                })
                .collect();
            if let Some(menu) = self.group_menu.as_mut() {
                menu.playlists = true;
            }
            let playlists = self.group_menu_entries();
            self.group_menu = None;
            self.native_menu(position, root, vec![("playlists", playlists)], window, cx);
        } else if let Some((position, _, _)) = self.collections_menu {
            let root = self.collections_menu_entries();
            self.collections_menu = None;
            self.native_menu(position, root, vec![], window, cx);
        } else if let Some(menu) = self.header_menu.as_ref() {
            let position = menu.position;
            let root = self.header_menu_entries();
            self.header_menu = None;
            self.native_menu(position, root, vec![], window, cx);
        }
    }

    fn native_menu(
        &mut self,
        position: Point<Pixels>,
        root: Vec<Entry>,
        subs: Vec<(&'static str, Vec<Entry>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut actions = vec![];
        let items = native_items(&root, &subs, &mut vec![], &mut actions);
        let Some(chosen) = window.show_context_menu(position, items) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(path)) = chosen.await else {
                return;
            };
            if let Some((_, action)) = actions.into_iter().find(|(p, _)| *p == path) {
                let _ = this.update_in(cx, |this, window, cx| {
                    action(this, window, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
