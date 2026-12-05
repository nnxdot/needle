import SwiftUI

/// Two of the player's tools, as sheets from its foot, after the phone mockups: the sleep timer
/// (a moon, lit while it runs, with the time left) and speed and pitch. Both are the core's;
/// this is only their look.

/// "24:12", or "1:02:05".
func sleepClock(_ seconds: Double) -> String {
    let s = Int(max(0, seconds).rounded(.up))
    return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
}

/// "1.25×", "1×".
func speedName(_ speed: Float) -> String {
    var text = String(format: "%.2f", speed)
    while text.hasSuffix("0") { text.removeLast() }
    if text.hasSuffix(".") { text.removeLast() }
    return text + "×"
}

/// "+2 semitones", "−1 semitone", "+0 semitones".
func pitchName(_ semitones: Float) -> String {
    let value = (semitones * 10).rounded() / 10
    var number = String(format: "%.1f", abs(value))
    if number.hasSuffix(".0") { number.removeLast(2) }
    return (value < 0 ? "−" : "+") + number + (abs(value) == 1 ? " semitone" : " semitones")
}

extension SpeedPitch {
    /// The music plays as recorded.
    var neutral: Bool { abs(speed - 1) < 0.005 && abs(semitones) < 0.05 }
}

/// The moon in the player's foot: lit while the sleep timer runs, with the time left beside it.
struct SleepMoon: View {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        let running = store.sleep
        Button { window.sheet = .sleep } label: {
            HStack(spacing: 5) {
                Image(systemName: running == nil ? "moon" : "moon.fill")
                    .font(.needle(.title3).weight(running == nil ? .regular : .semibold))
                if let running {
                    Text(sleepClock(running.remaining)).font(.needle(.footnote).monospacedDigit().weight(.semibold))
                }
            }
            .foregroundStyle(running == nil ? .white.opacity(contrast.sign(0.7)) : ThemeColors.amber)
            .frame(minWidth: 44, minHeight: 44)
            .padding(.horizontal, running == nil ? 0 : 8)
            // Glass only while the timer runs, in the cover's colour as the player's other lit
            // signs; none while it is off.
            .glassEffect(running == nil ? .identity : .regular.tint((store.coverColor ?? .clear).opacity(0.3)), in: .capsule)
            .contentShape(Capsule())
        }
        .buttonStyle(Pressable.sign)
        .hoverEffect(.highlight)
        .toolPopover(["sleep"])
        .accessibilityLabel("Sleep timer")
        .accessibilityValue(running.map { "\(sleepClock($0.remaining)) left" } ?? "Off")
    }
}

/// A choice in a tool's sheet: lit while chosen; the lit glass glides from the chip chosen
/// before to this one (`space`).
private struct ToolChip: View {
    @Environment(Store.self) private var store
    let label: String
    let on: Bool
    var enabled = true
    let space: Namespace.ID
    let action: () -> Void

    var body: some View {
        // What the chip starts changes at once; only the lit glass glides, from its
        // container's animation.
        Button(action: action) {
            Text(label)
                .font(.needle(.subheadline).weight(.medium))
                .foregroundStyle(on ? AnyShapeStyle(store.colors.onAccent) : enabled ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
                .padding(.horizontal, 14).padding(.vertical, 8)
                .glassEffect(on ? .regular.tint(store.colors.accent).interactive() : .regular.interactive(), in: .capsule)
                .glassEffectID(on ? "chosen" : label, in: space)
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

extension View {
    /// A half-height tool sheet: the system's glass shows through (no page is painted in it),
    /// with words in the sheet's own light or dark and the accent.
    func toolSheet(_ store: Store) -> some View {
        self
            .scrollContentBackground(.hidden)
            .tint(store.colors.accent)
    }
}

/// The sleep timer: a time or the end of the song or album, with a soft fade; Start, or Turn
/// off while it runs.
struct SleepSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var chosen = 1
    @State private var fade = true
    @Namespace private var chips
    @Environment(\.dynamicTypeSize) private var textSize

    /// The chips: their names, and what they start.
    private static let choices: [(String, String, UInt32)] = [
        ("15 min", "minutes", 15), ("30 min", "minutes", 30), ("45 min", "minutes", 45),
        ("1 hour", "minutes", 60), ("End of song", "end_of_song", 0), ("End of album", "end_of_album", 0),
    ]

    var body: some View {
        // At very large text it scrolls, and may grow to the screen's height: Start can always
        // be reached. When it fits, it is the plain sheet (and popover) as before.
        ViewThatFits(in: .vertical) {
            form
            ScrollView { form }
                .scrollBounceBehavior(.basedOnSize)
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .presentationDetents(textSize.isAccessibilitySize ? [.medium, .large] : [.medium])
        .toolSheet(store)
        .onAppear {
            fade = store.core.sleepFade()
            if let running = store.sleep, let i = Self.choices.firstIndex(where: { $0.1 == running.kind && ($0.1 != "minutes" || $0.2 == running.minutes) }) {
                chosen = i
            }
        }
    }

    @ViewBuilder
    private var form: some View {
        let colors = store.colors
        let running = store.sleep
        let choice = Self.choices[chosen]
        let isRunning = running.map { $0.kind == choice.1 && (choice.1 != "minutes" || $0.minutes == choice.2) } ?? false
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Image(systemName: "moon.fill").foregroundStyle(ThemeColors.amber)
                    Text("Sleep timer").font(.needle(.title2).weight(.bold))
                    Spacer()
                    if let running {
                        Text(sleepClock(running.remaining)).font(.needle(.body).monospacedDigit()).foregroundStyle(ThemeColors.amber)
                    }
                }
                Text("Music stops softly when the time is up.").font(.needle(.subheadline)).foregroundStyle(.secondary)
            }
            GlassEffectContainer(spacing: 4) {
                FlowLayout(spacing: 8) {
                    ForEach(Array(Self.choices.enumerated()), id: \.offset) { i, item in
                        ToolChip(label: item.0, on: i == chosen, space: chips) { chosen = i }
                    }
                }
            }
            .motion(.smooth(duration: 0.22), value: chosen)
            Divider()
            Toggle(isOn: Binding(get: { running?.fade ?? fade }, set: { fade = $0; store.setSleepFade($0) })) {
                VStack(alignment: .leading, spacing: 1) {
                    Text("Fade out")
                    Text("Over the last minute").font(.needle(.caption)).foregroundStyle(.secondary)
                }
            }
            .tint(colors.accent)
            Button {
                if isRunning { store.cancelSleep() } else { store.startSleep(choice.1, minutes: choice.2) }
                dismiss()
            } label: {
                Text(isRunning ? "Turn off" : startLabel(choice))
                    .font(.needle(.body).weight(.semibold))
                    .frame(maxWidth: .infinity).padding(.vertical, 8)
            }
            .buttonStyle(.glassProminent)
            .foregroundStyle(colors.onAccent)
            if running != nil && !isRunning {
                Button("Turn off", role: .destructive) { store.cancelSleep(); dismiss() }
                    .frame(maxWidth: .infinity)
            }
        }
        .padding(22)
    }

    /// "Start · stops at 22:18".
    private func startLabel(_ choice: (String, String, UInt32)) -> String {
        switch choice.1 {
        case "end_of_song": return "Start · after this song"
        case "end_of_album": return "Start · after this album"
        default:
            let at = Date().addingTimeInterval(TimeInterval(choice.2) * 60)
            return "Start · stops at \(at.formatted(date: .omitted, time: .shortened))"
        }
    }
}

/// Speed and pitch: a speed from 0.5× to 2× (with chips), a pitch from −12 to +12 semitones,
/// Keep the pitch, and Only for this song.
struct SpeedSheet: View {
    @Environment(Store.self) private var store
    @Namespace private var chips
    /// The speed buttons' editor is open (its "Edit" is on the Speed line).
    @State private var editingSpeeds = false

    var body: some View {
        let colors = store.colors
        let tempo = store.tempo
        // The song playing now cannot have it (an outside player's song): it rests, with the
        // one quiet line, and comes back with the next song that can use it.
        let rest = store.restLine(.speed)
        let available = tempo.available && rest == nil
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text("Speed and pitch").font(.needle(.title2).weight(.bold))
                if let rest {
                    Text(rest).font(.needle(.subheadline)).foregroundStyle(.secondary)
                } else if !available {
                    Text("Off for this output, so the sound stays untouched.").font(.needle(.subheadline)).foregroundStyle(.secondary)
                }
                HStack {
                    Text("Speed").font(.needle(.body).weight(.semibold))
                    Spacer()
                    // "Edit" for the speed buttons sits on this line: the editor takes no room of its own.
                    Button(editingSpeeds ? "Done" : "Edit") { editingSpeeds.toggle() }
                        .buttonStyle(.plain)
                        .font(.needle(.subheadline).weight(.medium))
                        .foregroundStyle(editingSpeeds ? AnyShapeStyle(ThemeColors.amber) : AnyShapeStyle(.secondary))
                        .padding(.horizontal, 10)
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                        .disabled(!available)
                    Text(speedName(tempo.speed)).font(.needle(.body).monospacedDigit()).foregroundStyle(ThemeColors.amber)
                }
                Slider(value: Binding(get: { Double(tempo.speed) }, set: { v in change { $0.speed = Float((v * 20).rounded() / 20) } }), in: 0.5...2)
                    .tint(colors.accent)
                    .accessibilityLabel("Speed")
                    .accessibilityValue(speedName(tempo.speed))
                SpeedPresetRow(speed: tempo.speed, available: available, editing: editingSpeeds, space: chips) { speed in change { $0.speed = speed } }
                HStack {
                    Text("Pitch").font(.needle(.body).weight(.semibold))
                    Spacer()
                    Text(pitchName(tempo.semitones)).font(.needle(.body).monospacedDigit()).foregroundStyle(.secondary)
                }
                .padding(.top, 6)
                Slider(value: Binding(get: { Double(tempo.semitones) }, set: { v in change { $0.semitones = Float(v.rounded()) } }), in: -12...12, step: 1)
                    .tint(.secondary)
                    .accessibilityLabel("Pitch")
                    .accessibilityValue(pitchName(tempo.semitones))
                Toggle(isOn: Binding(get: { tempo.keepPitch }, set: { on in change { $0.keepPitch = on } })) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Keep the pitch")
                        Text("Faster without the chipmunk voice").font(.needle(.caption)).foregroundStyle(.secondary)
                    }
                }
                Toggle("Only for this song", isOn: Binding(get: { tempo.onlyThisSong }, set: { on in change { $0.onlyThisSong = on } }))
                // Its room is always kept and it only fades, so the sheet never changes height
                // while the speed is dragged across 1× (issue 7 of 2.1.0). The sheet is always
                // dark (it opens from the player), so the light amber as the speed above.
                let back = available && !tempo.neutral
                Button("As recorded") { change { $0.speed = 1; $0.semitones = 0 } }
                    .font(.needle(.body).weight(.semibold))
                    .foregroundStyle(ThemeColors.amber)
                    .opacity(back ? 1 : 0)
                    .allowsHitTesting(back)
                    .accessibilityHidden(!back)
                    .animation(Motion.fade(), value: back)
            }
            .tint(colors.accent)
            .disabled(!available)
            .padding(22)
        }
        .presentationDetents([.medium, .large])
        .toolSheet(store)
    }

    private func change(_ edit: (inout SpeedPitch) -> Void) {
        var next = store.tempo
        edit(&next)
        store.setTempo(next)
    }
}

/// The Speed and pitch sheet's speed buttons; "Edit" is on the sheet's Speed line. Editing, a tap
/// picks a button (1× stays), − and + move it a step of 0.05 past the others, Remove takes it
/// away (2 to 6 buttons), "+" adds one; "Done" ends it. The core keeps the buttons to its rules
/// (`setSpeedPresets`), the same on every system.
private struct SpeedPresetRow: View {
    @Environment(Store.self) private var store
    let speed: Float
    let available: Bool
    let editing: Bool
    let space: Namespace.ID
    let pick: (Float) -> Void
    @State private var presets: [Float] = []
    @State private var picked: Float?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            GlassEffectContainer(spacing: 4) {
                FlowLayout(spacing: 8) {
                    ForEach(presets, id: \.self) { value in
                        let one = abs(value - 1) < 0.0001
                        ToolChip(label: speedName(value),
                                 on: editing ? picked == value : available && abs(speed - value) < 0.005,
                                 enabled: available && !(editing && one), space: space) {
                            if editing { picked = value } else { pick(value) }
                        }
                    }
                    if editing, presets.count < 6 {
                        ToolChip(label: "+", on: false, enabled: available, space: space) { add() }
                            .accessibilityLabel("Add a speed")
                    }
                }
            }
            .motion(.smooth(duration: 0.22), value: speed)
            if editing, let value = picked {
                HStack(spacing: 12) {
                    Button { nudge(value, up: false) } label: { Image(systemName: "minus").frame(width: 44, height: 44) }
                        .accessibilityLabel("Slower")
                    Text(speedName(value)).font(.needle(.body).monospacedDigit().weight(.semibold))
                        .foregroundStyle(ThemeColors.amber).frame(minWidth: 52)
                    Button { nudge(value, up: true) } label: { Image(systemName: "plus").frame(width: 44, height: 44) }
                        .accessibilityLabel("Faster")
                    Spacer()
                    if presets.count > 2 {
                        Button("Remove") { keep(presets.filter { abs($0 - value) > 0.0001 }); picked = nil }
                            .foregroundStyle(.secondary)
                    }
                }
                .buttonStyle(.plain)
                .transition(.opacity)
            }
        }
        .onAppear { presets = store.core.speedPresets() }
        // A new edit starts with nothing picked.
        .onChange(of: editing) { picked = nil }
    }

    private func add() {
        guard let new = store.core.speedPresetAdded(presets: presets) else { return }
        keep(presets + [new])
        picked = new
    }

    private func nudge(_ value: Float, up: Bool) {
        let next = store.core.speedPresetStep(presets: presets, value: value, up: up)
        guard next != value else { return }
        keep(presets.map { abs($0 - value) < 0.0001 ? next : $0 })
        picked = next
    }

    private func keep(_ list: [Float]) {
        presets = list.sorted()
        if let kept = try? store.core.setSpeedPresets(presets: list) { presets = kept }
    }
}
