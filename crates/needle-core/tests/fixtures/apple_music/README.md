Answers of the Apple Music API, for the tests in `src/apple_music.rs` and
`src/apple_music_source.rs`.

- Files without `hand_` are RECORDED catalogue answers (storefront `us`, 2026-11-20), trimmed
  to the fields the tests read. No token and nothing personal is in them.
  - `artist_ive*`: IVE's artist answer with the views the client asks, the second page of its
    albums, the singles view after its first 10, and its `top-songs` view (115 songs, 2 pages).
  - `album_showgirl`: "The Life of a Showgirl", 12 songs and 1 music video.
  - `song_with_ids`: a song with its album's and artist's ids.
  - `page_end`: Apple's 404 for a page past the end of a list (code 40403).
- Files with `hand_` are WRITTEN BY HAND from the shapes in Apple's documentation: the
  listener's library, history, recommendations and ratings, and library items with their
  catalogue twin (`include=catalog`). No real library answer was seen.
