// A made-up music service for the website's pictures. Everything here is invented; the only
// address it uses is this computer's (the site's covers, served on 127.0.0.1).
function catalogue() {
  return { name: "Lantern", capabilities: ["search", "album", "artist", "song"], stream_only: true, sign_in: "none" };
}
const BASE = "http://127.0.0.1:8765/covers/";
const SONGS = [
  ["l1", "Night Swim", "Vera Lune", "Low Desert Nights", "low-desert", 214],
  ["l2", "Nightjar", "Copper Hollow", "Understory Songs", "understory", 198],
  ["l3", "Night Market", "The Quiet Hours", "Red Light Only", "red-light-only", 232],
  ["l4", "Late Night Radio", "Ines Marlow", "Afterglow", "single-needle", 187],
  ["l5", "Nightfall Waltz", "Vera Lune", "Low Desert Nights", "low-desert", 241],
];
function song_of(s) {
  return { id: s[0], title: s[1], artist: s[2], artist_id: "a-" + s[2], album: s[3],
           album_id: "al-" + s[4], duration: s[5], cover: BASE + s[4] + ".jpg", year: 2024,
           track: 1, disc: 1, format: "AAC" };
}
function find(query, kinds, page) {
  return { songs: SONGS.map(song_of), albums: [], artists: [], playlists: [], videos: [] };
}
function song(id) { return song_of(SONGS.find((s) => s[0] === id) || SONGS[0]); }
function album(id) {
  const list = SONGS.filter((s) => "al-" + s[4] === id).map(song_of);
  return { id: id, title: list[0].album, artist: list[0].artist, cover: list[0].cover, songs: list };
}
function artist(id) {
  const list = SONGS.filter((s) => "a-" + s[2] === id).map(song_of);
  return { id: id, name: list[0].artist, songs: list, albums: [] };
}
function stream(id) { return { url: "http://127.0.0.1:8765/silence.wav", format: "wav" }; }
