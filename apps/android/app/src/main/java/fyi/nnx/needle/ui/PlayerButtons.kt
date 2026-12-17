package fyi.nnx.needle.ui

import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.AvTimer
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.SyncAlt
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex

/**
 * The player's buttons (Settings › Appearance › Player buttons, the core's `player_buttons`):
 * every one, in Needle's own order. The player's main row shows the chosen ones of
 * [MainRowPlayerButtons], in the chosen order. The others have fixed places in the player now
 * (the heart beside the title, the pill of tools): they stay in the saved list, so another
 * version of Needle reads it as before, but nothing asks for them.
 */
val AllPlayerButtons = listOf("shuffle", "previous", "play", "next", "repeat", "favorite", "lyrics", "queue", "speakers")

/** The buttons of the player's main row: the ones Settings lets the listener choose and order. */
val MainRowPlayerButtons = listOf("shuffle", "previous", "play", "next", "repeat")

/** How many chosen buttons the player's main row holds; the rest go in the row under it. */
const val MainButtons = 5

/** A button's icon and name. */
fun playerButton(name: String): Pair<ImageVector, String> = when (name) {
    "shuffle" -> Icons.Rounded.Shuffle to "Shuffle"
    "previous" -> Icons.Rounded.SkipPrevious to "Previous"
    "play" -> Icons.Rounded.PlayArrow to "Play/Pause"
    "next" -> Icons.Rounded.SkipNext to "Next"
    "repeat" -> Icons.Rounded.Repeat to "Repeat"
    "favorite" -> Icons.Rounded.Favorite to "Favorite"
    "lyrics" -> LyricsIcon to "Lyrics"
    "queue" -> Icons.AutoMirrored.Rounded.QueueMusic to "Queue"
    else -> Icons.Rounded.Cast to "Speakers"
}

/** The chosen buttons, known ones only, each once, Play/Pause always among them. */
fun chosenButtons(stored: List<String>): List<String> {
    val known = stored.filter { it in AllPlayerButtons }.distinct()
    return if ("play" in known) known else listOf("play") + known
}

/** The tools this app can put in the pill, in Needle's own order. */
internal val AppPillTools = listOf("lyrics", "queue", "speakers", "sleep", "speed", "sound", "loop", "video", "timing")

/**
 * Every tool the pill under the player can hold (the core's `player_tools`, the same on every
 * app), those this app can show; More is not one of them: it is always there, last.
 */
val PillTools: List<String> by lazy {
    runCatching { core.playerTools() }.getOrNull()?.filter { it in AppPillTools }?.takeIf { it.isNotEmpty() } ?: AppPillTools
}

/** The most tools the pill holds, More not counted (the core's `player_tools_max`). */
val MaxPillTools: Int by lazy { runCatching { core.playerToolsMax().toInt() }.getOrNull()?.takeIf { it > 0 } ?: 4 }

/** The pill's chosen tools (the core's `player_tools`): known ones only, each once, at most [MaxPillTools]. */
fun chosenPillTools(stored: List<String>): List<String> = orderedTools(stored, PillTools, MaxPillTools)

internal fun orderedTools(stored: List<String>, supported: List<String>, limit: Int): List<String> =
    stored.filter { it in supported }.distinct().take(limit.coerceAtLeast(0))

internal fun toolAvailable(name: String, computer: Boolean, videoAvailable: Boolean): Boolean = when (name) {
    "speed", "sound", "timing" -> !computer
    "video" -> videoAvailable
    else -> true
}

/** A tool's icon and name, as Settings shows it. */
fun pillTool(name: String): Pair<ImageVector, String> = when (name) {
    "lyrics" -> LyricsIcon to "Lyrics"
    "queue" -> Icons.AutoMirrored.Rounded.QueueMusic to "Up next"
    "speakers" -> Icons.Rounded.Cast to "Play on"
    "sleep" -> Icons.Rounded.Bedtime to "Sleep timer"
    "speed" -> Icons.Rounded.Speed to "Speed and pitch"
    "sound" -> Icons.Rounded.Equalizer to "Equalizer"
    "loop" -> Icons.Rounded.SyncAlt to "A-B loop"
    "video" -> Icons.Rounded.Movie to "Song or video"
    else -> Icons.Rounded.AvTimer to "Time the lyrics"
}

/**
 * The editor under the Player buttons row: a small copy of the player (the heart beside the
 * title, its main row, and the pill of tools under it, More always last) and, below, what is
 * not on it. Held and dragged, a button or a tool moves; dragged out, it leaves; dragged in, it
 * joins where it is let go. A tap takes one off (or puts it on, below). Play/Pause and More
 * always stay; the pill holds at most [MaxPillTools] tools. Saved in the core's settings, the
 * same on every app: `player_buttons`, `player_tools`, `player_heart`.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PlayerButtonsEditor(
    buttons: List<String>,
    save: (List<String>) -> Unit,
    tools: List<String>,
    saveTools: (List<String>) -> Unit,
    heart: Boolean,
    saveHeart: (Boolean) -> Unit,
    material: Boolean = false,
) {
    // Only the main row's buttons are offered. The others keep their saved place after them.
    val stored = chosenButtons(buttons)
    val chosen = stored.filter { it in MainRowPlayerButtons }
    val kept = stored.filter { it !in MainRowPlayerButtons }
    val onChange: (List<String>) -> Unit = { save(it + kept) }
    val unused = MainRowPlayerButtons.filter { it !in chosen }
    // The pill's tools, and the ones in More.
    val pill = chosenPillTools(tools)
    val outOfPill = PillTools.filter { it !in pill }
    // Where each button, each tool, the player, and the pill sit on screen, for a drag's drop.
    val places = remember { mutableStateMapOf<String, Rect>() }
    val toolPlaces = remember { mutableStateMapOf<String, Rect>() }
    var player by remember { mutableStateOf(Rect.Zero) }
    var pillArea by remember { mutableStateOf(Rect.Zero) }
    // What is held: "button:<name>" or "tool:<name>".
    var dragging by remember { mutableStateOf<String?>(null) }
    var moved by remember { mutableStateOf(Offset.Zero) }
    val scheme = MaterialTheme.colorScheme
    val ink = if (material) scheme.onSurface else Color.White

    fun remove(name: String) {
        if (name == "play") showMessage("Play/Pause always stays") else onChange(chosen - name)
    }
    fun add(name: String, at: Int = chosen.size) {
        val rest = chosen - name
        onChange(rest.take(at.coerceIn(0, rest.size)) + name + rest.drop(at.coerceIn(0, rest.size)))
    }
    // Let go at `point`: in the player, the button goes before the first one it is left of
    // (row by row); outside it, it leaves.
    fun drop(name: String, point: Offset) {
        if (!player.inflate(24f).contains(point)) {
            if (name in chosen) remove(name)
            return
        }
        val others = chosen - name
        val index = others.indexOfFirst { other ->
            val r = places[other] ?: return@indexOfFirst false
            point.y < r.top || (point.y <= r.bottom && point.x < r.center.x)
        }.let { if (it < 0) others.size else it }
        add(name, index)
    }

    fun takeTool(name: String) = saveTools(pill - name)
    fun putTool(name: String, at: Int = pill.size) {
        val rest = pill - name
        if (name !in pill && rest.size >= MaxPillTools) {
            showMessage("The tools bar holds $MaxPillTools tools. Take one out first.")
            return
        }
        val i = at.coerceIn(0, rest.size)
        saveTools(rest.take(i) + name + rest.drop(i))
    }
    // Let go at `point`: on the pill, the tool goes before the first one it is left of; off it,
    // it leaves the pill (and is in More).
    fun dropTool(name: String, point: Offset) {
        if (!pillArea.inflate(24f).contains(point)) {
            if (name in pill) takeTool(name)
            return
        }
        val others = pill - name
        val index = others.indexOfFirst { other ->
            val r = toolPlaces[other] ?: return@indexOfFirst false
            point.x < r.center.x
        }.let { if (it < 0) others.size else it }
        putTool(name, index)
    }

    // One round piece: a button, a tool, the heart, or More. `drag`: what is done where it is
    // let go (null: it does not move).
    @Composable
    fun Piece(
        key: String,
        icon: ImageVector,
        label: String,
        inPlayer: Boolean,
        clickLabel: String,
        onClick: () -> Unit,
        where: MutableMap<String, Rect>? = null,
        name: String = key,
        drag: ((Offset) -> Unit)? = null,
        big: Boolean = false,
        tint: Color? = null,
        actions: List<CustomAccessibilityAction> = emptyList(),
    ) {
        val lift = dragging == key
        // A different button can change without restarting this pointer handler.
        val dropNow by rememberUpdatedState(drag)
        Box(
            Modifier
                .zIndex(if (lift) 1f else 0f)
                .onGloballyPositioned { if (where != null) where[name] = it.boundsInRoot() }
                .graphicsLayer {
                    if (lift) {
                        translationX = moved.x
                        translationY = moved.y
                        scaleX = 1.15f
                        scaleY = 1.15f
                    }
                }
                .size(if (big) 44.dp else 38.dp)
                .clip(CircleShape)
                .background(if (big) scheme.primary else if (inPlayer) ink.copy(alpha = 0.12f) else scheme.surfaceContainerHighest)
                .then(if (inPlayer) Modifier else Modifier.border(0.5.dp, scheme.outlineVariant, CircleShape))
                .then(
                    if (drag == null) Modifier
                    else Modifier.pointerInput(key, inPlayer) {
                        detectDragGesturesAfterLongPress(
                            onDragStart = { dragging = key; moved = Offset.Zero },
                            onDragEnd = {
                                val start = where?.get(name)?.center ?: Offset.Zero
                                dropNow?.invoke(start + moved)
                                dragging = null
                                moved = Offset.Zero
                            },
                            onDragCancel = { dragging = null; moved = Offset.Zero },
                        ) { change, amount -> change.consume(); moved += amount }
                    },
                )
                .clickable(onClickLabel = clickLabel, onClick = onClick)
                .semantics {
                    contentDescription = label
                    if (actions.isNotEmpty()) customActions = actions
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                icon,
                contentDescription = null,
                tint = tint ?: if (big) scheme.onPrimary else if (inPlayer) ink else scheme.onSurface,
                modifier = Modifier.size(if (big) 24.dp else 20.dp),
            )
        }
    }

    @Composable
    fun Button(name: String, inPlayer: Boolean) {
        val (icon, label) = playerButton(name)
        val i = chosen.indexOf(name)
        Piece(
            "button:$name", icon, label, inPlayer,
            clickLabel = if (inPlayer) "Take off the player" else "Put on the player",
            onClick = { if (inPlayer) remove(name) else add(name) },
            where = places, name = name,
            drag = { drop(name, it) },
            big = name == "play",
            actions = buildList {
                if (inPlayer && i > 0) add(CustomAccessibilityAction("Move earlier") { onChange(chosen.toMutableList().apply { add(i - 1, removeAt(i)) }); true })
                if (inPlayer && i in 0 until chosen.size - 1) add(CustomAccessibilityAction("Move later") { onChange(chosen.toMutableList().apply { add(i + 1, removeAt(i)) }); true })
            },
        )
    }

    @Composable
    fun ToolPiece(name: String, inPill: Boolean) {
        val (icon, label) = pillTool(name)
        val i = pill.indexOf(name)
        Piece(
            "tool:$name", icon, label, inPill,
            clickLabel = if (inPill) "Remove from the tools bar" else "Add to the tools bar",
            onClick = { if (inPill) takeTool(name) else putTool(name) },
            where = toolPlaces, name = name,
            drag = { dropTool(name, it) },
            actions = buildList {
                if (inPill && i > 0) add(CustomAccessibilityAction("Move earlier") { saveTools(pill.toMutableList().apply { add(i - 1, removeAt(i)) }); true })
                if (inPill && i in 0 until pill.size - 1) add(CustomAccessibilityAction("Move later") { saveTools(pill.toMutableList().apply { add(i + 1, removeAt(i)) }); true })
            },
        )
    }

    @Composable
    fun Heart(inPlayer: Boolean) = Piece(
        "heart", Icons.Rounded.Favorite, "Heart", inPlayer,
        clickLabel = if (inPlayer) "Take off the player" else "Put on the player",
        onClick = { saveHeart(!inPlayer) },
        tint = if (inPlayer) scheme.primary else null,
    )

    // The player, small: dark as the real one, the song's title with its heart, its main row
    // and the row under it, and the pill of tools.
    Column(
        Modifier
            .fillMaxWidth()
            .onGloballyPositioned { player = it.boundsInRoot() }
            .clip(RoundedCornerShape(16.dp))
            .background(if (material) scheme.surfaceContainerHigh else Color(0xFF1B1918))
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // The title and the artist as two faint lines, the heart at their right.
        Row(Modifier.fillMaxWidth().heightIn(min = 38.dp).padding(start = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.fillMaxWidth(0.55f).height(9.dp).clip(CircleShape).background(ink.copy(alpha = 0.5f)))
                Box(Modifier.fillMaxWidth(0.35f).height(7.dp).clip(CircleShape).background(ink.copy(alpha = 0.25f)))
            }
            if (heart) Heart(inPlayer = true)
        }
        Row(Modifier.fillMaxWidth().heightIn(min = 46.dp), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
            chosen.take(MainButtons).forEach { Button(it, inPlayer = true) }
        }
        if (chosen.size > MainButtons) {
            Row(
                Modifier.fillMaxWidth().clip(CircleShape).background(ink.copy(alpha = 0.06f)).padding(4.dp),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) { chosen.drop(MainButtons).forEach { Button(it, inPlayer = true) } }
        }
        // The pill: its tools, then More, which always stays last.
        Row(
            Modifier
                .fillMaxWidth()
                .onGloballyPositioned { pillArea = it.boundsInRoot() }
                .clip(CircleShape)
                .background(ink.copy(alpha = 0.06f))
                .padding(4.dp),
            horizontalArrangement = Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            pill.forEach { ToolPiece(it, inPill = true) }
            if (!material) Piece("more", Icons.Rounded.MoreHoriz, "More", inPlayer = true, clickLabel = "More always stays", onClick = { showMessage("More always stays, last: it has what is not in the pill") })
        }
    }
    Text(
        if (unused.isEmpty() && heart) "Every button is on the player." else "Not on the player",
        style = MaterialTheme.typography.labelMedium,
        color = scheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 4.dp),
    )
    if (unused.isNotEmpty() || !heart) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            unused.forEach { Button(it, inPlayer = false) }
            if (!heart) Heart(inPlayer = false)
        }
    }
    Text(
        if (material) "Other tools in More" else "In More, not in the pill",
        style = MaterialTheme.typography.labelMedium,
        color = scheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 4.dp),
    )
    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        outOfPill.forEach { ToolPiece(it, inPill = false) }
    }
    Text(
        if (material) "Hold and drag to rearrange. Tap to add or remove a button. The tools bar holds up to $MaxPillTools."
        else "Hold a button to drag it. A tap takes it off, or puts it on. The pill holds $MaxPillTools tools.",
        style = MaterialTheme.typography.bodySmall,
        color = scheme.onSurfaceVariant,
    )
}
