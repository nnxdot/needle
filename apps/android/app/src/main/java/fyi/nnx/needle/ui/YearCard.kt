package fyi.nnx.needle.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat

/**
 * Save picture, with the old storage permission asked for first before Android 10 (Pictures
 * needs none from Android 10 on).
 */
@Composable
fun rememberSaveStory(): (Int) -> Unit {
    val context = LocalContext.current
    var waiting by remember { mutableIntStateOf(0) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok -> if (ok && waiting != 0) saveStoryPicture(context, waiting) }
    return { year ->
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED
        ) {
            waiting = year
            ask.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
        } else saveStoryPicture(context, year)
    }
}

/**
 * The way into the year story (YEAR-STORY.md): on History, and on Home from December to January.
 * The phone's card: off-black, the year's colours standing still, a 2x2 mosaic of the year's
 * covers, the title, the hours, a round play button. A tap opens the story out of it; a long
 * press has the old year page's actions. Nothing while there is no listening.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun YearCard(from: String, home: Boolean = false) {
    val year by rememberLoaded(home) { storyYear(home) }
    val y = year ?: return
    val story by rememberLoaded(y) { loadStory(y) }
    val years by rememberLoaded { runCatching { listeningYears() }.getOrDefault(emptyList()) }
    val save = rememberSaveStory()
    val haptics = rememberHaptics()
    val interaction = remember { MutableInteractionSource() }
    var menu by remember { mutableStateOf(false) }
    var others by remember { mutableStateOf(false) }
    val hours = story?.hours ?: 0
    val pal = story?.palettes?.firstOrNull() ?: listOf(StoryAmber, StoryInk, StoryInk)
    Box(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 8.dp)) {
        Box(
            Modifier
                .fillMaxWidth()
                .height(84.dp)
                .storyOrigin(from)
                .pressScale(interaction, .98f, 18.dp)
                .clip(RoundedCornerShape(18.dp))
                .drawBehind {
                    drawRect(StoryInk)
                    aurora(pal[0], pal.getOrElse(1) { StoryInk }, pal.getOrElse(2) { StoryInk }, 0f, .5f)
                    grain()
                    drawRoundRect(StoryAmber.copy(alpha = .22f), cornerRadius = CornerRadius(18.dp.toPx()), style = Stroke(1.dp.toPx()))
                }
                .combinedClickable(
                    interactionSource = interaction,
                    indication = null,
                    onClickLabel = "Play your year",
                    onLongClickLabel = "More for your year",
                    onLongClick = { haptics(true); menu = true },
                ) { YearStoryUi.open(y, from) }
                .semantics(mergeDescendants = true) { contentDescription = "Your $y in music, ${hoursWord(hours)}" },
        ) {
            StoryMosaic(story, Modifier.align(Alignment.CenterStart).padding(start = 10.dp).size(64.dp))
            Column(Modifier.align(Alignment.CenterStart).padding(start = 88.dp, end = 60.dp)) {
                Text("Your $y in music", fontFamily = StoryDisplay, fontWeight = FontWeight.ExtraBold, fontSize = 18.sp, lineHeight = 19.sp, letterSpacing = (-.01).em, color = StoryPaper, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (hours > 0) Text(hoursWord(hours), fontFamily = StoryText, fontWeight = FontWeight.Medium, fontSize = 12.sp, color = StoryPaper.copy(alpha = .7f), maxLines = 1, modifier = Modifier.padding(top = 2.dp))
            }
            Box(Modifier.align(Alignment.CenterEnd).padding(end = 14.dp).size(36.dp).clip(CircleShape).background(StoryPaper), contentAlignment = Alignment.Center) {
                Canvas(Modifier.size(11.dp, 14.dp).padding(start = 1.dp)) {
                    drawPath(Path().apply { moveTo(0f, 0f); lineTo(size.width, size.height / 2); lineTo(0f, size.height); close() }, StoryInk)
                }
            }
        }
        GlassMenu(expanded = menu, onDismissRequest = { menu = false }, offset = androidx.compose.ui.unit.DpOffset(16.dp, 0.dp)) {
            DropdownMenuItem(text = { Text("Play top 50") }, onClick = { menu = false; story?.let(::playYearTop) })
            DropdownMenuItem(text = { Text("Make a playlist") }, onClick = { menu = false; story?.let(::saveYearPlaylist) })
            DropdownMenuItem(text = { Text("Save picture") }, onClick = { menu = false; save(y) })
            if (years.orEmpty().any { it != y }) DropdownMenuItem(text = { Text("Other years") }, onClick = { menu = false; others = true })
        }
        GlassMenu(expanded = others, onDismissRequest = { others = false }, offset = androidx.compose.ui.unit.DpOffset(16.dp, 0.dp)) {
            years.orEmpty().filter { it != y }.forEach { other ->
                DropdownMenuItem(text = { Text("$other") }, onClick = { others = false; YearStoryUi.open(other, from) })
            }
        }
    }
}
