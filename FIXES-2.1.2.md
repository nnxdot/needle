# Tester reports for 2.1.2

Reported by testers on 2026-12-02 (mostly a Pixel 9 Pro on Android 17 with Needle 2.1.0, the Glass
look). The owner said "work on these now" on 2026-12-04. Pictures and videos are in
`C:\Users\amber\Documents\MusicPlayer-206\artifacts\fixes-2.1.2\` (file names below). The
`item4.jpg` to `item8.jpg` strips there are 8 to 10 frames taken from each video.

1. **DJ mode (idea).** With the Record look (the vinyl record in the player), dragging on the record
   scratches like a DJ: the sound follows the hand, forwards and backwards. A second tester: put a
   tonearm (a needle) on the record; lift it off to stop the record, put it back to play.
   (`a0335d57.png`, `7a755f85.png`)
2. **Too much height padding everywhere on Android.** Chips (Genre map "More genres"), the
   Map/Cloud/Bubbles segmented bar, the History header card and the Listens/Numbers chips have big
   vertical padding. The tester's example of a better density: a compact filter sheet with tight
   chips (another app). (`e921adc1.png`, `b02e8d5c.png`, `979f502b.png`)
3. **Own speeds (idea).** In the Speed and pitch sheet, let people change the speed buttons (now
   0.75, 1.0, 1.25, 1.5, 2.0). This tester wants 0.85 and 0.9 instead of 2.0. The editor should
   take little space, because people change it rarely. (`52b04a68.png`)
4. **Bug, Android: translation turns off.** Changing the player look turns lyrics translation off.
   (`1a285b06.png`, `1d8c6f7b.mp4`, strip `item4.jpg`)
5. **Bugs, Android, Record look.** a) Going back to the player, the middle cover (the record label)
   shows before the player is there, flying over the page. b) The mini player does not keep room
   for the lyrics line, so it jumps when the lyrics finish loading. (`fb2ea25b.png`, `e1dc40e2.mp4`,
   strip `item5.jpg`)
6. **Bug, Android: Up next dragged from the bottom.** Dragging up from the bottom of the player shows
   Up next, but a) it has no frosted glass look, b) on release it snaps and a new, correct drawer
   opens, c) the dragged one misses the total time ("15 songs" without "1 h 0 min"). Tapping the Up
   next button is fine. (`fa25a703.png`, `e15b7aee.png`, `c959c384.png`, `e47510c5.png`,
   `cf8f3238.mp4`, strip `item6.jpg`)
7. **Bug: lyrics drift when the speed is not 1x.** Timed lyrics run out of step with the song at
   other playback speeds. (`1ce01534.mp4`, strip `item7.jpg`)
8. **Bug, Android: predictive back jitters when cancelled.** Start the back swipe, then move the
   finger all the way back to the start edge: the page jitters instead of settling. Seen on a
   playlist page and others. (`c54939ed.mp4`, strip `item8.jpg`)
9. **Bug: "Time the lyrics" on a streamed song.** On a plugin song (YouTube Music), the lyrics
   editor shows "That song is no longer in the library" with Retry, although the lyrics load and
   work. (`50ba541e.png`, also in `1ce01534.mp4`)
   - **Also, Android Glass look: hard cut-off edge when scrolling.** On History, rows scroll under
     the Listens/Numbers chips and are cut by a hard edge (half a row shows); on an album page, rows
     show under the top bar the same way. (`7f130116.png`, `20e98619.png`, `53884619.png`)
10. **Android: pill corners do not match.** In the segmented tabs (Genres, Decades …), the selected
    inner pill's corner radius does not fit the outer pill: the gap at the ends is uneven, it is
    not concentric. (`49fe03c4.png`)
