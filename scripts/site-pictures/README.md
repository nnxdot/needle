# Pictures for the website

Real screenshots of Needle for needle.nnx.fyi, from a made-up library: the site's own made-up
albums (website/site/src/lib/albums.js; the covers are free Unsplash photos), as silent FLAC
files with tags and real-looking sizes, made-up plays, and drawn made-up artist pictures. No
one's own music, names, or folders.

1. `python library.py <music> <repo>/website/site/public/img/covers`: 12 albums, 38 songs,
   about 1.1 GB (16-bit / 44.1 kHz, and 24-bit / 96 kHz for Red Light Only).
2. Give a new data folder an empty `secrets.json` (`{}`), so the test copy never touches the
   system's password store. Then scan the music folder into it (`needle --data-dir <data> scan
   <music>`, or the app's Add folder).
3. `python history.py <data>/library.db`: 795 plays over the past year, mostly late at night,
   favourites, and play counts.
4. `python artists.py <data>`: a drawn picture for each made-up artist (needs `blake3`): a
   figure from the side, lit from behind, with a microphone or headphones; bands are groups.
5. For the Sakura look, copy `sakura.toml` into `<data>/themes/`.
6. Copy `lantern/` into `<data>/plugins/`, then `python extras.py <data>`: the made-up
   Lantern plugin on (its songs for Search; covers from `http://127.0.0.1:8765/covers/<album
   id>.jpg`, the site's covers as JPEG, served on this computer only), Inter for text and
   titles, and the playlists `Late drives` and `Sunday coffee`.

Windows and Linux test copies take these switches (crates/needle/src/ui/bench.rs):
`NEEDLE_SHOW_PAGE` (home, albums, crate, artists, numbers, history, year, server, songs,
settings:N:scroll, search:words), `NEEDLE_SHOW_PANEL` (details, queue, lyrics),
`NEEDLE_SHOW_PLAY` (a rule, such as `album = "Harbor Lights"`) with `NEEDLE_SHOW_SEEK`
(seconds), `NEEDLE_SHOW_SCROLL` (pixels), and `NEEDLE_SHOW_BIG`.

## The computer pictures from Linux (2.1.0, on a boat.dev VM)

- A release build of `needle-desktop` under `Xvfb :99 -screen 0 3200x2100x24`, with Mesa's
  software Vulkan (`mesa-vulkan-drivers`), and `GPUI_X11_SCALE_FACTOR=2`: the window is
  2760 x 1760, twice the 1380 x 880 of the pictures before.
- With no window manager the window draws only once it has the focus:
  `xdotool windowfocus <window>` (and the mouse off it), then `import -window <window>`.
- Sound to a PulseAudio null sink (`module-null-sink`, the default sink): silent. The VM's
  outside network off (`boat network set <id> deny`) while the app runs.
- `TZ` set so it is evening there (Home says Good evening).
- The pages used for 2.1.0: `home`, `albums`, `crate` (each with the queue panel), `artists`
  (lyrics panel), `numbers`, `songs` (playing Red Light Only), `settings:3:1500` (Appearance,
  at Seek bar and Buttons), `search:night` with `NEEDLE_SHOW_SCROLL=650`, and
  `NEEDLE_SHOW_BIG=lyrics`; Harbor Lights playing from 80 s.
- WebP: `cwebp -q 90 -m 6 -sharp_yuv`, the same file names (`win-*.webp`).
- Linux shows no video picture (a video plays as its sound), so `win-video.webp` stays the
  Windows picture.
