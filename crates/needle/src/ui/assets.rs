use anyhow::Result;
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// Shapes made while Needle runs (the year story's outlined year, its ring of words), served
/// at `needle/made/<name>.svg`. Each name is drawn once and kept: GPUI keeps its own copy.
static MADE: LazyLock<RwLock<HashMap<String, Vec<u8>>>> = LazyLock::new(Default::default);

/// Keep `svg` (a whole document) under `name`; returns its asset path.
pub fn put_made(name: &str, svg: String) -> SharedString {
    if let Ok(mut made) = MADE.write() {
        made.entry(name.to_string()).or_insert_with(|| svg.into_bytes());
    }
    format!("needle/made/{name}.svg").into()
}

/// Whether a shape is kept under `name` already.
pub fn has_made(name: &str) -> bool {
    MADE.read().is_ok_and(|made| made.contains_key(name))
}

/// Needle's own icon set: 24px grid, 1.7px round strokes. Filled glyphs opt in with `fill`.
pub struct Assets;

const FILLED: &str = "fill='currentColor' stroke='none'";

fn shape(name: &str) -> Option<String> {
    let heart = "M12 20s-7.2-4.4-9.1-9.1C1.5 7.4 3.9 4 7.4 4c2 0 3.5 1.1 4.6 2.7C13.1 5.1 14.6 4 16.6 4c3.5 0 5.9 3.4 4.5 6.9C19.2 15.6 12 20 12 20z";
    let star = "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8z";
    Some(match name {
        // The list pages' Columns button: three sliders.
        "columns" => "<path d='M4 6h16M4 12h16M4 18h16'/><circle cx='8' cy='6' r='2.2' fill='currentColor'/><circle cx='16' cy='12' r='2.2' fill='currentColor'/><circle cx='10' cy='18' r='2.2' fill='currentColor'/>".into(),
        // The transport sits in a symmetric button. Centre the ink in the 24x24 viewBox.
        "transport-play" => format!("<path d='M5.4 4.8v14.4a.8.8 0 0 0 1.2.7l11.6-7.2a.8.8 0 0 0 0-1.4L6.6 4.1a.8.8 0 0 0-1.2.7z' {FILLED}/>"),
        "play" => format!("<path d='M7.5 4.8v14.4a.8.8 0 0 0 1.2.7l11.6-7.2a.8.8 0 0 0 0-1.4L8.7 4.1a.8.8 0 0 0-1.2.7z' {FILLED}/>"),
        "pause" => format!("<rect x='6' y='4.5' width='4.2' height='15' rx='1.2' {FILLED}/><rect x='13.8' y='4.5' width='4.2' height='15' rx='1.2' {FILLED}/>"),
        "next" => format!("<path d='M5.5 5.9v12.2a1 1 0 0 0 1.55.83l9.2-6.1a1 1 0 0 0 0-1.66l-9.2-6.1A1 1 0 0 0 5.5 5.9z' {FILLED}/><path d='M17.8 5.2v13.6' stroke-width='2.4'/>"),
        "previous" => format!("<path d='M18.5 5.9v12.2a1 1 0 0 1-1.55.83l-9.2-6.1a1 1 0 0 1 0-1.66l9.2-6.1a1 1 0 0 1 1.55.83z' {FILLED}/><path d='M6.2 5.2v13.6' stroke-width='2.4'/>"),
        "shuffle" => "<path d='M16 3h5v5M4 20 21 3M21 16v5h-5M15 15l6 6M4 4l5 5'/>".into(),
        "repeat" => "<path d='m17 2 4 4-4 4'/><path d='M3 11v-1a4 4 0 0 1 4-4h14'/><path d='m7 22-4-4 4-4'/><path d='M21 13v1a4 4 0 0 1-4 4H3'/>".into(),
        "repeat-one" => "<path d='m17 2 4 4-4 4'/><path d='M3 11v-1a4 4 0 0 1 4-4h14'/><path d='m7 22-4-4 4-4'/><path d='M21 13v1a4 4 0 0 1-4 4H3'/><path d='M11 10.5l1.5-1v5'/>".into(),
        "volume" => "<path d='M11 5 6 9H3v6h3l5 4z'/><path d='M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13'/>".into(),
        "volume-low" => "<path d='M11 5 6 9H3v6h3l5 4z'/><path d='M15.5 8.5a5 5 0 0 1 0 7'/>".into(),
        "volume-off" => "<path d='M11 5 6 9H3v6h3l5 4z'/><path d='m16 9 6 6M22 9l-6 6'/>".into(),
        "queue" => "<path d='M3 6h14M3 12h10M3 18h7'/><path d='M16 14.5v6.5l5-3.2z' fill='currentColor'/>".into(),
        "songs" => "<path d='M9 18V5l11-2v13'/><circle cx='6' cy='18' r='3'/><circle cx='17' cy='16' r='3'/>".into(),
        "albums" => "<circle cx='12' cy='12' r='9'/><circle cx='12' cy='12' r='2.5'/>".into(),
        "video" => "<rect x='2.5' y='5' width='19' height='14' rx='3'/><path d='M10 9.2v5.6l4.8-2.8z' fill='currentColor'/>".into(),
        "artists" => "<rect x='9' y='2.5' width='6' height='11.5' rx='3'/><path d='M5 11a7 7 0 0 0 14 0M12 18v3.5M8.5 21.5h7'/>".into(),
        "genres" => "<path d='M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4z'/><circle cx='16.5' cy='16.5' r='3.5'/>".into(),
        "heart" => format!("<path d='{heart}'/>"),
        "heart-fill" => format!("<path d='{heart}' {FILLED}/>"),
        "star" => format!("<path d='{star}'/>"),
        "star-fill" => format!("<path d='{star}' {FILLED}/>"),
        "discord" => "<rect x='3' y='6' width='18' height='12' rx='5'/><circle cx='9' cy='12' r='1.4' fill='currentColor'/><circle cx='15' cy='12' r='1.4' fill='currentColor'/><path d='M8 6l1-2M16 6l-1-2'/>".into(),
        "drum" => "<ellipse cx='12' cy='8' rx='8' ry='3'/><path d='M4 8v7c0 1.7 3.6 3 8 3s8-1.3 8-3V8'/><path d='M8 10.8V18M16 10.8V18'/><path d='m15 2 3 4M9 2 6 6' />".into(),
        "wave" => "<path d='M3 12h2M7 8v8M11 5v14M15 9v6M19 7v10M21 12h0'/>".into(),
        "blank" => String::new(),
        "home" => "<path d='M3.5 10.5 12 3.5l8.5 7'/><path d='M5.5 9v10.5a1 1 0 0 0 1 1H10v-6h4v6h3.5a1 1 0 0 0 1-1V9'/>".into(),
        "recent" => "<circle cx='12' cy='12' r='9'/><path d='M12 7v5l3.2 2'/>".into(),
        "history" => "<path d='M3 20h18'/><path d='M6.5 16v-4M11 16V6M15.5 16V9.5M20 16v-8'/>".into(),
        "plus" => "<path d='M12 5v14M5 12h14'/>".into(),
        "search" => "<circle cx='11' cy='11' r='6.5'/><path d='m20 20-4.4-4.4'/>".into(),
        "settings" => "<path d='M3 6h11M18 6h3M3 12h5M12 12h9M3 18h13M20 18h1'/><circle cx='16' cy='6' r='2'/><circle cx='10' cy='12' r='2'/><circle cx='18' cy='18' r='2'/>".into(),
        "folder" => "<path d='M3 7.5A2.5 2.5 0 0 1 5.5 5H9l2 2.5h7.5A2.5 2.5 0 0 1 21 10v7.5a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5z'/>".into(),
        "playlist" => "<path d='M3 6h13M3 11h13M3 16h7'/><circle cx='16.5' cy='18' r='2.5'/><path d='M19 18V9.5l2.5-1'/>".into(),
        "smart" => "<path d='M11 3.5l1.7 4.6 4.8 1.6-4.8 1.6L11 16l-1.7-4.7-4.8-1.6 4.8-1.6z'/><path d='M18 14.5l.8 2.1 2.2.8-2.2.8-.8 2.3-.8-2.3-2.2-.8 2.2-.8z'/>".into(),
        "more" => format!("<circle cx='5.5' cy='12' r='1.6' {FILLED}/><circle cx='12' cy='12' r='1.6' {FILLED}/><circle cx='18.5' cy='12' r='1.6' {FILLED}/>"),
        "close" => "<path d='M6 6l12 12M18 6 6 18'/>".into(),
        "loop" => "<path d='M4 12a8 8 0 0 1 13.7-5.6L20 8.5'/><path d='M20 4v4.5h-4.5'/><path d='M20 12a8 8 0 0 1-13.7 5.6L4 15.5'/><path d='M4 20v-4.5h4.5'/>".into(),
        "radio" => "<path d='M4.9 19.1C1 15.2 1 8.8 4.9 4.9'/><path d='M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5'/><circle cx='12' cy='12' r='2'/><path d='M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5'/><path d='M19.1 4.9C23 8.8 23 15.1 19.1 19'/>".into(),
        "silk" => "<path d='M2 9c7-12 13 12 20 0M2 15c7-12 13 12 20 0'/>".into(),
        "prism" => "<path d='M3 6v12M7.5 4v16M12 2v20M16.5 4v16M21 6v12'/>".into(),
        "blend" => "<circle cx='9' cy='12' r='6'/><circle cx='15' cy='12' r='6'/>".into(),
        "cast" => "<path d='M2 8V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-6'/><path d='M2 12a9 9 0 0 1 8 8'/><path d='M2 16a5 5 0 0 1 4 4'/><line x1='2' x2='2.01' y1='20' y2='20'/>".into(),
        "wrench" => "<path d='M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z'/>".into(),
        "check" => "<path d='m5 12.5 4.5 4.5L19 7'/>".into(),
        "chevron-right" => "<path d='m9.5 6 6 6-6 6'/>".into(),
        "chevron-left" => "<path d='m14.5 6-6 6 6 6'/>".into(),
        "chevron-down" => "<path d='m6 9.5 6 6 6-6'/>".into(),
        "arrow-up" => "<path d='M12 19V5M6 11l6-6 6 6'/>".into(),
        "arrow-down" => "<path d='M12 5v14M6 13l6 6 6-6'/>".into(),
        "signal" => "<path d='M2 12h3.5l2.5-7 4 14 3-10 2 5h5'/>".into(),
        "tag" => "<path d='M3.5 12.2V4.5a1 1 0 0 1 1-1h7.7l8.3 8.3a1 1 0 0 1 0 1.4l-7.3 7.3a1 1 0 0 1-1.4 0z'/><circle cx='8' cy='8' r='1.4'/>".into(),
        "external" => "<path d='M14 4h6v6M20 4l-8.5 8.5M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10'/>".into(),
        "copy" => "<rect x='8.5' y='8.5' width='12' height='12' rx='2'/><path d='M15.5 8.5V5a1.5 1.5 0 0 0-1.5-1.5H5A1.5 1.5 0 0 0 3.5 5v9A1.5 1.5 0 0 0 5 15.5h3.5'/>".into(),
        "panel" => "<rect x='3' y='4' width='18' height='16' rx='2.5'/><path d='M15 4v16'/>".into(),
        "menu" => "<path d='M4 7h16M4 12h16M4 17h16'/>".into(),
        "trash" => "<path d='M4 7h16M9.5 7V4.5h5V7M6 7l1 12.5a1 1 0 0 0 1 .9h8a1 1 0 0 0 1-.9L18 7'/>".into(),
        "edit" => "<path d='M4 20h4.5L19.3 9.2a2 2 0 0 0 0-2.8l-1.7-1.7a2 2 0 0 0-2.8 0L4 15.5z'/><path d='m13.5 6 4.5 4.5'/>".into(),
        "speaker" => "<rect x='5.5' y='3' width='13' height='18' rx='2.5'/><circle cx='12' cy='14.5' r='3'/><circle cx='12' cy='7.5' r='1'/>".into(),
        "account" => "<circle cx='12' cy='8.5' r='4'/><path d='M4.5 20.5a7.5 7.5 0 0 1 15 0'/>".into(),
        "info" => "<circle cx='12' cy='12' r='9'/><path d='M12 11v5.5M12 7.6v.1'/>".into(),
        "alert" => "<path d='M12 3.5 2.5 20h19z'/><path d='M12 10v4.5M12 17.2v.1'/>".into(),
        "globe" => "<circle cx='12' cy='12' r='9'/><path d='M3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3z'/>".into(),
        // A server rack, for songs from a music server.
        "server" => "<rect x='3.5' y='4' width='17' height='7' rx='2'/><rect x='3.5' y='13' width='17' height='7' rx='2'/><path d='M7.5 7.4v.2M7.5 16.4v.2'/>".into(),
        // One note: the placeholder mark for Apple Music songs (named in `marks::APPLE_MUSIC_MARK`).
        "music-note" => "<path d='M13.4 16.6V4.4l5.6 1.8'/><circle cx='10.1' cy='16.6' r='3.3' fill='currentColor' stroke='none'/>".into(),
        "undo" => "<path d='M9 14 4 9l5-5'/><path d='M4 9h10.5a5.5 5.5 0 0 1 0 11H11'/>".into(),
        // A speech bubble with quotation marks in it: words, in the strokes of the other icons
        // (two filled drops, each with its tail, read clearly at 14 px).
        "lyrics" => format!("<path d='M6.5 3.8h11a3 3 0 0 1 3 3v6.7a3 3 0 0 1-3 3h-5.8l-4.3 3.6a.5.5 0 0 1-.8-.4v-3.2h-.1a3 3 0 0 1-3-3V6.8a3 3 0 0 1 3-3z'/><circle cx='9.4' cy='11.4' r='1.65' {FILLED}/><path d='M7.85 11.2c0-1.9.8-3.1 2.3-3.7' stroke-width='1.5'/><circle cx='14.6' cy='11.4' r='1.65' {FILLED}/><path d='M13.05 11.2c0-1.9.8-3.1 2.3-3.7' stroke-width='1.5'/>"),
        // The quality badge's mark (Lossless, Hi-Res Lossless): a small record, Needle's own,
        // drawn heavier so it holds at 11 px.
        "badge-lossless" => format!("<circle cx='12' cy='12' r='8.4' stroke-width='2.6'/><circle cx='12' cy='12' r='3.1' {FILLED}/>"),
        "mini" =>"<rect x='3' y='5' width='18' height='14' rx='2.5'/><rect x='11.5' y='11.5' width='7' height='5' rx='1' fill='currentColor' stroke='none'/>".into(),
        "expand" => "<path d='M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7'/>".into(),
        "fullscreen" => "<path d='M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5'/>".into(),
        "fullscreen-exit" => "<path d='M9 4v5H4M15 4v5h5M20 15h-5v5M4 15h5v5'/>".into(),
        "minus" => "<path d='M6 12h12'/>".into(),
        "pin" => "<path d='M9 4h6l-1 6 3 3H7l3-3z'/><path d='M12 13v7'/>".into(),
        "pin-fill" => format!("<path d='M9 4h6l-1 6 3 3H7l3-3z' {FILLED}/><path d='M12 13v7'/>"),
        "eq" => "<path d='M5 4v16M12 4v16M19 4v16'/><rect x='3' y='13' width='4' height='3' rx='1' fill='currentColor'/><rect x='10' y='7' width='4' height='3' rx='1' fill='currentColor'/><rect x='17' y='11' width='4' height='3' rx='1' fill='currentColor'/>".into(),
        "grip" => format!("<circle cx='9' cy='6' r='1.3' {FILLED}/><circle cx='15' cy='6' r='1.3' {FILLED}/><circle cx='9' cy='12' r='1.3' {FILLED}/><circle cx='15' cy='12' r='1.3' {FILLED}/><circle cx='9' cy='18' r='1.3' {FILLED}/><circle cx='15' cy='18' r='1.3' {FILLED}/>"),
        "command" => "<path d='M9 6.5A2.5 2.5 0 1 0 6.5 9H9zM15 6.5A2.5 2.5 0 1 1 17.5 9H15zM9 17.5A2.5 2.5 0 1 1 6.5 15H9zM15 17.5a2.5 2.5 0 1 0 2.5-2.5H15zM9 9h6v6H9z'/>".into(),
        "palette" => format!("<path d='M12 3a9 9 0 1 0 0 18c1.1 0 1.8-.9 1.5-1.9l-.3-1a1.8 1.8 0 0 1 1.7-2.4H17a4 4 0 0 0 4-4C21 6.9 17 3 12 3z'/><circle cx='7.5' cy='11' r='1.2' {FILLED}/><circle cx='10' cy='7' r='1.2' {FILLED}/><circle cx='15' cy='7.5' r='1.2' {FILLED}/>"),
        "plugin" => "<path d='M9 3v4M15 3v4M7 7h10v4a5 5 0 0 1-10 0z'/><path d='M12 16v5'/>".into(),
        "stems" => "<path d='m12 2.5 9 4.8-9 4.8-9-4.8z'/><path d='m3 12 9 4.8 9-4.8'/><path d='m3 16.6 9 4.8 9-4.8'/>".into(),
        "import" => "<path d='M12 3v12M7 10l5 5 5-5'/><path d='M4 17v2.5A1.5 1.5 0 0 0 5.5 21h13a1.5 1.5 0 0 0 1.5-1.5V17'/>".into(),
        // The Record look's arm, drawn as big as the record (Android's: from its pivot at the
        // top right to the outer grooves), and the dark dot on its pivot.
        "record-arm" => "<path d='M23.04 0.96 17.52 7.2' stroke-width='0.72'/><circle cx='23.04' cy='0.96' r='1.08' fill='currentColor' stroke='none'/>".into(),
        "record-arm-dot" => "<circle cx='23.04' cy='0.96' r='0.43' fill='currentColor' stroke='none'/>".into(),
        // The same arm with its pivot in the middle (drawn 0.8 of the record across), so it
        // can turn about the pivot: lifted off the record and put back (DJ mode).
        "record-arm-pivot" => "<path d='M12 12 5.1 19.8' stroke-width='0.9'/><circle cx='12' cy='12' r='1.35' fill='currentColor' stroke='none'/>".into(),
        "record-arm-pivot-dot" => "<circle cx='12' cy='12' r='0.54' fill='currentColor' stroke='none'/>".into(),
        "moon" => "<path d='M20 15.5A8.5 8.5 0 0 1 8.5 4a8.5 8.5 0 1 0 11.5 11.5z'/>".into(),
        "moon-fill" => "<path d='M20 15.5A8.5 8.5 0 0 1 8.5 4a8.5 8.5 0 1 0 11.5 11.5z' fill='currentColor'/>".into(),
        "speed" => "<path d='M4.5 17a8.5 8.5 0 1 1 15 0'/><path d='m12 13 4-4.5'/><circle cx='12' cy='13' r='1.2' fill='currentColor'/>".into(),
        "keyboard" => "<rect x='2.5' y='6' width='19' height='12' rx='2.5'/><path d='M6.5 10h.01M10 10h.01M14 10h.01M17.5 10h.01M8 14h8'/>".into(),
        "logo" => "<circle cx='11' cy='13' r='8.5'/><circle cx='11' cy='13' r='2.2' fill='currentColor'/><path d='M21.5 2.5 14.8 9.2'/><path d='M7 9.8a5.3 5.3 0 0 1 2.6-2' opacity='.6'/>".into(),
        _ => return None,
    })
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path
            .strip_prefix("needle/made/")
            .and_then(|p| p.strip_suffix(".svg"))
        {
            return Ok(MADE
                .read()
                .ok()
                .and_then(|made| made.get(name).cloned())
                .map(Cow::Owned));
        }
        if path == "needle/settings.svg" {
            return gpui_component_assets::Assets.load("icons/settings.svg");
        }
        // A plugin's own mark: its path data, filled in the ink it is drawn in.
        if let Some(key) = path
            .strip_prefix("needle/mark/")
            .and_then(|p| p.strip_suffix(".svg"))
            && let Some(mark) = super::marks::plugin_mark(key)
        {
            return Ok(Some(Cow::Owned(format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'><path d='{mark}' fill='currentColor'/></svg>").into_bytes())));
        }
        if let Some(name) = path
            .strip_prefix("needle/")
            .and_then(|p| p.strip_suffix(".svg"))
            && let Some(shape) = shape(name)
        {
            return Ok(Some(Cow::Owned(format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='1.7' stroke-linecap='round' stroke-linejoin='round'>{shape}</svg>").into_bytes())));
        }
        gpui_component_assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_component_assets::Assets.list(path)
    }
}
