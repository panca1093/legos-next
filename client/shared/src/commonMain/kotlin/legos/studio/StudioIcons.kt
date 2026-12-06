package legos.studio

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonObject

// Lucide paths match the prototype's icon set. See files/licenses/lucide.txt.
internal enum class Glyph(vararg outlines: String) {
    Home("M4 3h5q1 0 1 1v5q0 1 -1 1h-5q-1 0 -1 -1v-5q0 -1 1 -1Z", "M15 3h5q1 0 1 1v5q0 1 -1 1h-5q-1 0 -1 -1v-5q0 -1 1 -1Z", "M15 14h5q1 0 1 1v5q0 1 -1 1h-5q-1 0 -1 -1v-5q0 -1 1 -1Z", "M4 14h5q1 0 1 1v5q0 1 -1 1h-5q-1 0 -1 -1v-5q0 -1 1 -1Z"),
    Chat("M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z", "m10 8-3 3 3 3", "m14 14 3-3-3-3"),
    Tree("M20 10a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1h-2.5a1 1 0 0 1-.8-.4l-.9-1.2A1 1 0 0 0 15 3h-2a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1Z", "M20 21a1 1 0 0 0 1-1v-3a1 1 0 0 0-1-1h-2.9a1 1 0 0 1-.88-.55l-.42-.85a1 1 0 0 0-.92-.6H13a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1Z", "M3 5a2 2 0 0 0 2 2h3", "M3 3v13a2 2 0 0 0 2 2h3"),
    LeftPanel("M5 3h14q2 0 2 2v14q0 2 -2 2h-14q-2 0 -2 -2v-14q0 -2 2 -2Z", "M9 3v18"),
    Panel("M5 3h14q2 0 2 2v14q0 2 -2 2h-14q-2 0 -2 -2v-14q0 -2 2 -2Z", "M15 3v18"),
    Search("m21 21-4.34-4.34", "M3 11a8 8 0 1 0 16 0a8 8 0 1 0 -16 0Z"),
    Sun("M8 12a4 4 0 1 0 8 0a4 4 0 1 0 -8 0Z", "M12 2v2", "M12 20v2", "m4.93 4.93 1.41 1.41", "m17.66 17.66 1.41 1.41", "M2 12h2", "M20 12h2", "m6.34 17.66-1.41 1.41", "m19.07 4.93-1.41 1.41"),
    Moon("M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401"),
    Plus("M5 12h14", "M12 5v14"),
    Close("M18 6 6 18", "m6 6 12 12"),
    Left("m12 19-7-7 7-7", "M19 12H5"),
    Right("M5 12h14", "m12 5 7 7-7 7"),
    File("M4 22h14a2 2 0 0 0 2-2V7l-5-5H6a2 2 0 0 0-2 2v4", "M14 2v4a2 2 0 0 0 2 2h4", "m5 12-3 3 3 3", "m9 18 3-3-3-3"),
    Goal("M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0Z", "M6 12a6 6 0 1 0 12 0a6 6 0 1 0 -12 0Z", "M10 12a2 2 0 1 0 4 0a2 2 0 1 0 -4 0Z"),
    Memory("M12 18V5", "M15 13a4.17 4.17 0 0 1-3-4 4.17 4.17 0 0 1-3 4", "M17.598 6.5A3 3 0 1 0 12 5a3 3 0 1 0-5.598 1.5", "M17.997 5.125a4 4 0 0 1 2.526 5.77", "M18 18a4 4 0 0 0 2-7.464", "M19.967 17.483A4 4 0 1 1 12 18a4 4 0 1 1-7.967-.517", "M6 18a4 4 0 0 1-2-7.464", "M6.003 5.125a4 4 0 0 0-2.526 5.77"),
    History("M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8", "M3 3v5h5", "M12 7v5l4 2"),
    Send("m5 12 7-7 7 7", "M12 19V5"),
    Agent("m16.24 7.76-1.804 5.411a2 2 0 0 1-1.265 1.265L7.76 16.24l1.804-5.411a2 2 0 0 1 1.265-1.265z", "M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0Z"),
    Network("M17 16h4q1 0 1 1v4q0 1 -1 1h-4q-1 0 -1 -1v-4q0 -1 1 -1Z", "M3 16h4q1 0 1 1v4q0 1 -1 1h-4q-1 0 -1 -1v-4q0 -1 1 -1Z", "M10 2h4q1 0 1 1v4q0 1 -1 1h-4q-1 0 -1 -1v-4q0 -1 1 -1Z", "M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3", "M12 12V8"),
    Metrics("M3 3v16a2 2 0 0 0 2 2h16", "M18 17V9", "M13 17V5", "M8 17v-3"),
    Settings("M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915", "M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0Z"),
    Branch("M6 3L6 15", "M15 6a3 3 0 1 0 6 0a3 3 0 1 0 -6 0Z", "M3 18a3 3 0 1 0 6 0a3 3 0 1 0 -6 0Z", "M18 9a9 9 0 0 1-9 9"),
    Repo("M9 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v5", "M11 12a2 2 0 1 0 4 0a2 2 0 1 0 -4 0Z", "M18 19c-2.8 0-5-2.2-5-5v8", "M18 19a2 2 0 1 0 4 0a2 2 0 1 0 -4 0Z"),
    Terminal("M12 19h8", "m4 17 6-6-6-6"),
    Review("M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z", "m9 12 2 2 4-4"),
    Writer("M12.67 19a2 2 0 0 0 1.416-.588l6.154-6.172a6 6 0 0 0-8.49-8.49L5.586 9.914A2 2 0 0 0 5 11.328V18a1 1 0 0 0 1 1z", "M16 8 2 22", "M17.5 15H9"),
    Specialist("M14 2v6a2 2 0 0 0 .245.96l5.51 10.08A2 2 0 0 1 18 22H6a2 2 0 0 1-1.755-2.96l5.51-10.08A2 2 0 0 0 10 8V2", "M6.453 15h11.094", "M8.5 2h7"),
    Clip("m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551"),
    Stop("M5 3h14q2 0 2 2v14q0 2 -2 2h-14q-2 0 -2 -2v-14q0 -2 2 -2Z"),
    ChevronRight("m9 18 6-6-6-6"),
    Warning("m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3", "M12 9v4", "M12 17h.01"),
    Check("M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0Z", "m9 12 2 2 4-4"),
    Pending("M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0Z"),
    Account("M7 8a5 5 0 1 0 10 0a5 5 0 1 0 -10 0Z", "M20 21a8 8 0 0 0-16 0"),
    Folder("M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"),
    Copy("M10 8h10q2 0 2 2v10q0 2-2 2H10q-2 0-2-2V10q0-2 2-2Z", "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"),
    Pencil("M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z", "m15 5 4 4"),

    ;

    val paths = outlines.map { PathParser().parsePathString(it).toPath() }
}

@Composable
internal fun LineIcon(glyph: Glyph, color: Color = StudioTheme.current.muted, size: Int = 16, stroke: Float = 1.85f) {
    Canvas(Modifier.size(size.dp)) {
        val ratio = this.size.width / 24f
        scale(ratio, ratio, pivot = Offset.Zero) {
            val style = Stroke(stroke, cap = StrokeCap.Round, join = StrokeJoin.Round)
            glyph.paths.forEach { drawPath(it, color, style = style) }
        }
    }
}

@Composable
internal fun AgentMark(agent: JsonObject?, size: Int = 20) {
    val c = StudioTheme.current
    val role = agent?.text("role").orEmpty().lowercase()
    val (glyph, fallback) = when {
        "review" in role || "security" in role -> Glyph.Review to c.reviewer
        "engineer" in role || "build" in role || "implement" in role || "developer" in role -> Glyph.Terminal to c.builder
        "writer" in role || "research" in role -> Glyph.Writer to c.writer
        agent?.flag("can_lead") == true || "lead" in role || "plan" in role -> Glyph.Agent to c.lead
        else -> Glyph.Specialist to c.tester
    }
    val color = agent?.text("color")?.removePrefix("#")?.takeIf { it.length == 6 }
        ?.toLongOrNull(16)?.let { Color((it or 0xff000000).toInt()) } ?: fallback
    val label = listOfNotNull(agent?.text("name"), agent?.text("role")).filter { it.isNotBlank() }.joinToString(" · ")
    Box(
        Modifier.size(size.dp).background(color.copy(alpha = 0.1f), RoundedCornerShape(if (size >= 28) 8.dp else 5.dp))
            .then(if (label.isBlank()) Modifier else Modifier.semantics { contentDescription = label }),
        contentAlignment = Alignment.Center,
    ) {
        LineIcon(glyph, color, when { size >= 28 -> 14; size >= 20 -> 12; else -> 10 }, 2.1f)
    }
}

internal val riseEasing = CubicBezierEasing(0.16f, 1f, 0.3f, 1f)

// Design system §2.6: new content rises 6 dp and fades in over 180 ms.
@Composable
internal fun Modifier.rise(animate: Boolean = true): Modifier {
    val progress = remember { Animatable(if (animate) 0f else 1f) }
    LaunchedEffect(Unit) { progress.animateTo(1f, tween(180, easing = riseEasing)) }
    return graphicsLayer {
        alpha = progress.value
        translationY = (1f - progress.value) * 6.dp.toPx()
    }
}

@Composable
internal fun Spinner(color: Color = StudioTheme.current.accent, size: Int = 12) {
    val angle by rememberInfiniteTransition().animateFloat(0f, 360f,
        infiniteRepeatable(tween(800, easing = LinearEasing), RepeatMode.Restart))
    Canvas(Modifier.size(size.dp).rotate(angle).semantics { contentDescription = "Working" }) {
        val width = 2.dp.toPx()
        drawArc(color, 0f, 270f, false, topLeft = Offset(width / 2, width / 2),
            size = androidx.compose.ui.geometry.Size(this.size.width - width, this.size.height - width),
            style = Stroke(width, cap = StrokeCap.Round))
    }
}

@Composable
internal fun Chevron(expanded: Boolean, color: Color = StudioTheme.current.muted, size: Int = 12) {
    val turn by animateFloatAsState(if (expanded) 90f else 0f, tween(150))
    Box(Modifier.rotate(turn)) { LineIcon(Glyph.ChevronRight, color, size) }
}
