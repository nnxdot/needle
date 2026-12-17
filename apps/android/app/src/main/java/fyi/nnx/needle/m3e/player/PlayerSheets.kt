package fyi.nnx.needle.m3e.player

import androidx.compose.runtime.Composable
import fyi.nnx.needle.ui.Ui

/*
 * The player's sheets that can also open from outside the player through `Ui.sheet`
 * (extras/Sheets.kt hosts them in its own sheet): the same bodies as the player's tool sheets
 * (Tools.kt), so they look and work the same from anywhere.
 */

private fun done() {
    Ui.sheet.value = null
}

@Composable
fun PlayOnSheet() = PlayOnBody(::done)

@Composable
fun SleepTimerSheet() = SleepTimerBody(::done)

@Composable
fun SpeedPitchSheet() = SpeedPitchBody(::done)
