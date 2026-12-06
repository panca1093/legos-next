package legos.studio

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.key.*
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import legos.studio.resources.Res
import legos.studio.resources.dm_sans
import legos.studio.resources.jetbrains_mono
import legos.studio.resources.plus_jakarta_sans
import org.jetbrains.compose.resources.Font

internal data class StudioColors(
    val canvas: Color, val surface: Color, val header: Color, val hover: Color,
    val line: Color, val strong: Color, val ink: Color, val body: Color, val muted: Color,
    val accent: Color, val selected: Color, val ok: Color, val warn: Color, val warnSurface: Color,
) {
    companion object {
        fun of(dark: Boolean) = if (dark) StudioColors(
            Color(0xff0b0f14), Color(0xff111720), Color(0xff161e29), Color(0xff1c2635),
            Color(0xff222d3d), Color(0xff324156), Color(0xfff1f5f9), Color(0xffcbd5e1), Color(0xff94a3b8),
            Color(0xff2dd4bf), Color(0xff13332f), Color(0xff4ade80), Color(0xfffbbf24), Color(0xff312816),
        ) else StudioColors(
            Color(0xfff4f6f8), Color.White, Color(0xfff8fafb), Color(0xfff1f5f7),
            Color(0xffe2e8ee), Color(0xffcbd5df), Color(0xff0f172a), Color(0xff475569), Color(0xff64748b),
            Color(0xff0f766e), Color(0xfff0fdfa), Color(0xff15803d), Color(0xffb45309), Color(0xfffffbeb),
        )
    }
}
internal val StudioTheme = staticCompositionLocalOf { StudioColors.of(false) }
private data class StudioType(val prose: FontFamily, val display: FontFamily, val mono: FontFamily)
private val StudioTypography = staticCompositionLocalOf {
    StudioType(FontFamily.SansSerif, FontFamily.SansSerif, FontFamily.Monospace)
}
internal val studioFrame = RoundedCornerShape(16.dp)
internal val studioControl = RoundedCornerShape(8.dp)

@Composable
internal fun StudioLabel(
    text: String, size: Int = 13, color: Color = StudioTheme.current.ink,
    bold: Boolean = false, code: Boolean = false, lines: Int = Int.MAX_VALUE,
    modifier: Modifier = Modifier,
) {
    val type = StudioTypography.current
    BasicText(text, modifier, style = TextStyle(
        color = color, fontSize = size.sp, lineHeight = (size + 6).sp,
        fontFamily = if (code) type.mono else if (bold && size >= 15) type.display else type.prose,
        fontWeight = if (bold) FontWeight.SemiBold else FontWeight.Normal,
    ), maxLines = lines, overflow = TextOverflow.Ellipsis)
}

@Composable
internal fun Action(
    label: String, enabled: Boolean = true, filled: Boolean = false, modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val c = StudioTheme.current
    Box(modifier.clip(studioControl).background(if (filled && enabled) c.accent else c.surface)
        .border(1.dp, if (enabled) c.line else Color.Transparent, studioControl)
        .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
        .heightIn(min = 34.dp).padding(horizontal = 11.dp, vertical = 6.dp), contentAlignment = Alignment.Center) {
        StudioLabel(label, 12, if (!enabled) c.muted else if (filled) c.surface else c.ink, bold = filled)
    }
}

@Composable
internal fun Input(
    value: String, hint: String, onChange: (String) -> Unit, modifier: Modifier = Modifier,
    multiline: Boolean = false, editable: Boolean = true,
) {
    val c = StudioTheme.current
    BasicTextField(value, onChange, modifier.fillMaxWidth().clip(studioControl)
        .border(1.dp, c.strong, studioControl).background(c.surface)
        .semantics { contentDescription = hint }
        .padding(horizontal = 12.dp, vertical = 9.dp),
        enabled = editable, singleLine = !multiline, minLines = if (multiline) 2 else 1,
        maxLines = if (multiline) 6 else 1, cursorBrush = SolidColor(c.accent),
        textStyle = TextStyle(color = c.ink, fontFamily = StudioTypography.current.prose, fontSize = 14.sp, lineHeight = 21.sp),
    ) { field ->
        Box {
            if (value.isEmpty()) StudioLabel(hint, 14, c.muted)
            field()
        }
    }
}

internal enum class Glyph { Home, Chat, Tree, Panel, Search, Sun, Moon, Plus, Close, Left, Right, File, Goal, Memory, History, Send, Agent }

@Composable
internal fun IconButton(glyph: Glyph, label: String, selected: Boolean = false, enabled: Boolean = true, size: Int = 32, action: () -> Unit) {
    val c = StudioTheme.current
    Box(Modifier.size(size.dp).clip(if (size >= 36) CircleShape else studioControl)
        .background(if (selected) c.selected else Color.Transparent)
        .semantics { contentDescription = label }
        .clickable(enabled = enabled, role = Role.Button, onClick = action), contentAlignment = Alignment.Center) {
        LineIcon(glyph, if (selected) c.accent else if (enabled) c.body else c.line)
    }
}

@Composable
internal fun LineIcon(glyph: Glyph, color: Color = StudioTheme.current.muted) {
    Canvas(Modifier.size(17.dp)) {
        val unit = size.width / 20
        fun pt(x: Int, y: Int) = Offset(unit * x, unit * y)
        fun line(x: Int, y: Int, a: Int, b: Int) = drawLine(color, pt(x, y), pt(a, b), 1.5.dp.toPx())
        fun box(x: Int, y: Int, w: Int, h: Int) =
            drawRect(color, pt(x, y), Size(w * unit, h * unit), style = Stroke(1.4.dp.toPx()))
        fun circle(x: Int, y: Int, radius: Int) =
            drawCircle(color, radius * unit, pt(x, y), style = Stroke(1.4.dp.toPx()))
        when (glyph) {
            Glyph.Home -> for (x in listOf(3, 11)) for (y in listOf(3, 11)) box(x, y, 5, 5)
            Glyph.Chat -> { box(3, 3, 14, 11); line(6, 14, 6, 18); line(6, 18, 10, 14); line(6, 8, 14, 8) }
            Glyph.Tree -> { box(3, 4, 14, 12); line(3, 7, 17, 7); line(8, 7, 8, 16) }
            Glyph.Panel -> { box(3, 4, 14, 12); line(13, 4, 13, 16) }
            Glyph.Search -> { circle(8, 8, 5); line(12, 12, 17, 17) }
            Glyph.Sun -> { circle(10, 10, 4); line(10, 1, 10, 4); line(10, 16, 10, 19); line(1, 10, 4, 10); line(16, 10, 19, 10) }
            Glyph.Moon -> { drawArc(color, 10f, 277f, false, pt(3, 3), Size(14 * unit, 14 * unit), style = Stroke(1.4.dp.toPx())); line(12, 3, 10, 8); line(10, 8, 12, 12); line(12, 12, 17, 12) }
            Glyph.Plus -> { line(10, 4, 10, 16); line(4, 10, 16, 10) }
            Glyph.Close -> { line(5, 5, 15, 15); line(15, 5, 5, 15) }
            Glyph.Left -> { line(5, 10, 16, 10); line(5, 10, 10, 5); line(5, 10, 10, 15) }
            Glyph.Right -> { line(4, 10, 15, 10); line(15, 10, 10, 5); line(15, 10, 10, 15) }
            Glyph.File -> { box(5, 2, 10, 16); line(7, 8, 13, 8); line(7, 12, 13, 12) }
            Glyph.Goal -> { circle(10, 10, 8); circle(10, 10, 4) }
            Glyph.Memory -> { box(4, 3, 12, 14); line(8, 3, 8, 17); line(10, 7, 14, 7) }
            Glyph.History -> { circle(10, 10, 7); line(10, 5, 10, 10); line(10, 10, 14, 12) }
            Glyph.Send -> { line(10, 4, 10, 17); line(10, 4, 4, 10); line(10, 4, 16, 10) }
            Glyph.Agent -> { circle(10, 10, 7); line(7, 13, 13, 7); line(7, 13, 9, 8); line(9, 8, 13, 7) }
        }
    }
}

@Composable
internal fun Studio(
    transport: DaemonTransport, initial: NodeConnection?, save: (NodeConnection?) -> Unit,
    platform: String, initialDark: Boolean = false,
    pickRepository: ((String) -> String?)? = null,
    canPickRepository: (String) -> Boolean = { true },
) {
    var connection by remember { mutableStateOf(initial) }
    var dark by remember { mutableStateOf(initialDark) }
    val type = StudioType(FontFamily(Font(Res.font.dm_sans)), FontFamily(Font(Res.font.plus_jakarta_sans)), FontFamily(Font(Res.font.jetbrains_mono)))
    CompositionLocalProvider(StudioTheme provides StudioColors.of(dark), StudioTypography provides type) {
        val activeConnection = connection
        if (activeConnection == null) {
            PairScreen(transport, platform, dark, { dark = !dark }) {
                save(it)
                connection = it
            }
        } else {
            key(activeConnection) {
                val scope = rememberCoroutineScope()
                val state = remember { StudioState(Daemon(transport, activeConnection), scope) { save(null); connection = null } }
                LaunchedEffect(state) {
                    try {
                        state.load()
                    } catch (cancelled: kotlinx.coroutines.CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        state.report(failure)
                    }
                }
                Workbench(state, dark, { dark = !dark }, pickRepository?.takeIf { canPickRepository(activeConnection.address) })
            }
        }
    }
}

private enum class StudioDialog { NewSession, EditSession, AddSpace, AddRepository, Search }

@Composable
private fun Workbench(
    state: StudioState, dark: Boolean, toggleTheme: () -> Unit, pickRepository: ((String) -> String?)?,
) {
    val c = StudioTheme.current
    var showLeft by remember { mutableStateOf(true) }
    var showRight by remember { mutableStateOf(true) }
    var compactPanel by remember { mutableStateOf("") }
    var inspector by remember { mutableStateOf(InspectorPage.Goal) }
    var dialog by remember { mutableStateOf<StudioDialog?>(null) }
    var page by remember { mutableStateOf(StudioPage.Sessions) }
    val home = page == StudioPage.Home
    val dataPage = page != StudioPage.Sessions && !home
    val goToPage: (StudioPage) -> Unit = { page = it; compactPanel = "" }
    val active = state.active
    val space = state.selectedSpace
    if (!state.loaded) {
        CenterCard {
            StudioLabel(if (state.problem.isBlank()) "Connecting to Legos…" else "Could not connect to Legos", 20, bold = true)
            if (state.problem.isNotBlank()) {
                StudioLabel(state.problem, color = c.warn)
                Action("Retry", !state.busy, filled = true) { state.action { state.load() } }
            }
        }
        return
    }
    if (state.spaces.isEmpty() || state.agents.none { it.flag("ready") }) {
        FirstWorkspace(state, pickRepository)
        return
    }

    val goalIds = state.thread.goals.takeIf { state.thread.tabId == active?.id }.orEmpty().map { it.id() }
    LaunchedEffect(active, space, goalIds) { state.follow(active, space, goalIds) }
    LaunchedEffect(space) {
        try {
            state.loadTree(space)
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            state.report(failure)
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(c.canvas)) {
        val phone = maxWidth < 600.dp
        val narrow = isCompact(maxWidth.value.toInt())
        val collapsesLeft = maxWidth < 760.dp
        val left = !collapsesLeft && showLeft
        val right = !narrow && showRight
        val openChat: (StudioTab) -> Unit = { state.open(it); compactPanel = ""; page = StudioPage.Sessions }
        LaunchedEffect(active?.id) {
            compactPanel = ""
            if (active != null) page = StudioPage.Sessions
        }
        val addSession = { dialog = StudioDialog.NewSession }
        val addSpace = { dialog = StudioDialog.AddSpace }
        val addRepository = { dialog = StudioDialog.AddRepository }
        Column(Modifier.fillMaxSize()
            .onPreviewKeyEvent { event ->
                if (event.type != KeyEventType.KeyDown || !(event.isCtrlPressed || event.isMetaPressed)) false
                else when (event.key) {
                    Key.K -> { dialog = StudioDialog.Search; true }
                    Key.B -> { if (collapsesLeft) compactPanel = if (compactPanel == "spaces") "" else "spaces" else showLeft = !showLeft; true }
                    Key.I -> { if (narrow) compactPanel = if (compactPanel == "inspector") "" else "inspector" else showRight = !showRight; true }
                    else -> false
                }
            }) {
            Row(Modifier.weight(1f)) {
                if (!phone) Rail(dark, page, toggleTheme, goToPage, { dialog = StudioDialog.Search })
                Column(Modifier.weight(1f).fillMaxHeight().padding(start = if (phone) 7.dp else 0.dp, top = 9.dp, end = 9.dp, bottom = 9.dp)
                    .clip(studioFrame).background(c.surface).border(1.dp, c.line, studioFrame)) {
                    if (!dataPage) Row(Modifier.fillMaxWidth().height(44.dp).background(c.header), verticalAlignment = Alignment.CenterVertically) {
                        Row(Modifier.then(if (left) Modifier.width(280.dp) else Modifier).padding(horizontal = 8.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            if (!phone) StudioLabel("Legos", 14, bold = true, modifier = Modifier.padding(start = 4.dp, end = 4.dp))
                            IconButton(Glyph.Tree, "Spaces and agents", left || compactPanel == "spaces") {
                                if (collapsesLeft) compactPanel = if (compactPanel == "spaces") "" else "spaces" else showLeft = !showLeft
                            }
                            if (!phone) {
                                if (left) Spacer(Modifier.weight(1f))
                                IconButton(Glyph.Left, "Previous tab", enabled = state.canGoBack) { state.go(-1); page = StudioPage.Sessions }
                                IconButton(Glyph.Right, "Next tab", enabled = state.canGoForward) { state.go(1); page = StudioPage.Sessions }
                            }
                        }
                        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()).padding(horizontal = 6.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                            state.tabs.forEach { tab ->
                                Row(Modifier.widthIn(max = 220.dp).clip(studioControl)
                                    .background(if (tab == active && !home) c.selected else c.header)
                                    .border(1.dp, if (tab == active && !home) c.line else Color.Transparent, studioControl),
                                    verticalAlignment = Alignment.CenterVertically) {
                                    Row(Modifier.weight(1f, fill = false).clickable(role = Role.Tab) { openChat(tab) }
                                        .padding(start = 7.dp, top = 6.dp, bottom = 6.dp),
                                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                        LineIcon(if (tab.kind.isChat) Glyph.Agent else Glyph.File)
                                        StudioLabel(tab.title, 12, bold = tab == active, lines = 1)
                                    }
                                    IconButton(Glyph.Close, "Close ${tab.title}", size = 26) { state.close(tab) }
                                }
                            }
                        }
                        if (active?.kind == TabKind.Session && !home) {
                            IconButton(Glyph.File, "Edit session", size = 28) { dialog = StudioDialog.EditSession }
                        }
                        IconButton(Glyph.Plus, "New session", action = addSession)
                        if (right && !home) InspectorTabs(inspector) { inspector = it }
                        IconButton(Glyph.Panel, "Inspector", right || compactPanel == "inspector") {
                            if (narrow) compactPanel = if (compactPanel == "inspector") "" else "inspector" else showRight = !showRight
                        }
                    }
                    Rule()
                    if (state.problem.isNotBlank()) {
                        Row(Modifier.fillMaxWidth().background(c.warnSurface).padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                            StudioLabel(state.problem, 12, c.warn, modifier = Modifier.weight(1f))
                            IconButton(Glyph.Close, "Dismiss error") { state.problem = "" }
                        }
                    }
                    Row(Modifier.fillMaxWidth().weight(1f)) {
                        if (left && !home && !dataPage) {
                            WorkspaceTree(state, addSpace, addRepository, addSession, openChat, Modifier.width(280.dp)) { dialog = StudioDialog.Search }
                            Rule(vertical = true)
                        }
                        Box(Modifier.weight(1f).fillMaxHeight()) {
                            when {
                                dataPage -> StudioPageContent(state, page, openChat)
                                compactPanel == "spaces" -> WorkspaceTree(state, addSpace, addRepository, addSession, openChat, Modifier.fillMaxSize()) { dialog = StudioDialog.Search }
                                compactPanel == "inspector" -> Column(Modifier.fillMaxSize()) {
                                    InspectorTabs(inspector) { inspector = it }
                                    Rule()
                                    Inspector(state, active, inspector, Modifier.weight(1f), openChat)
                                }
                                home -> WorkspaceHome(state, { state.selectSpace(it); page = StudioPage.Sessions }, addSession, addSpace)
                                active == null -> WorkspaceHome(state, { state.selectSpace(it); addSession() }, addSession, addSpace)
                                !active.kind.isChat -> Editor(state, active)
                                else -> SessionPane(state, active, Modifier.fillMaxSize())
                            }
                        }
                        if (right && !home && !dataPage) {
                            Rule(vertical = true)
                            Inspector(state, active, inspector, Modifier.width(320.dp), openChat)
                        }
                    }
                }
            }
            if (phone) {
                Rule()
                Row(Modifier.fillMaxWidth().background(c.surface).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.SpaceEvenly) {
                    StudioPage.entries.forEach { target ->
                        IconButton(target.glyph, target.label, page == target && compactPanel == "", size = 42) { goToPage(target) }
                    }
                    IconButton(Glyph.Search, "Search", size = 42) { dialog = StudioDialog.Search }
                    IconButton(if (dark) Glyph.Sun else Glyph.Moon, "Switch theme", size = 42, action = toggleTheme)
                }
            }
        }
        when (dialog) {
            StudioDialog.NewSession -> NewSessionDialog(state, { dialog = null }, { openChat(it); dialog = null })
            StudioDialog.EditSession -> active?.let { EditSessionDialog(state, it) { dialog = null } }
            StudioDialog.AddSpace -> AddSpaceDialog(state, pickRepository) { dialog = null }
            StudioDialog.AddRepository -> AddRepositoryDialog(state, space, pickRepository) { dialog = null }
            StudioDialog.Search -> SearchDialog(state, { dialog = null }) { openChat(it); dialog = null }
            null -> Unit
        }
    }
}

@Composable
private fun Rail(dark: Boolean, page: StudioPage, toggleTheme: () -> Unit, goToPage: (StudioPage) -> Unit, search: () -> Unit) {
    val c = StudioTheme.current
    Column(Modifier.width(72.dp).fillMaxHeight().padding(vertical = 13.dp), horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.SpaceBetween) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(c.accent)
                .clickable(role = Role.Button) { goToPage(StudioPage.Home) }, contentAlignment = Alignment.Center) {
                StudioLabel("L", 18, c.surface, bold = true)
            }
            Column(Modifier.clip(RoundedCornerShape(24.dp)).background(c.surface).border(1.dp, c.line, RoundedCornerShape(24.dp)).padding(4.dp)) {
                IconButton(Glyph.Sun, "Light theme", !dark, size = 34) { if (dark) toggleTheme() }
                IconButton(Glyph.Moon, "Dark theme", dark, size = 34) { if (!dark) toggleTheme() }
            }
        }
        Column(Modifier.clip(RoundedCornerShape(24.dp)).background(c.surface).border(1.dp, c.line, RoundedCornerShape(24.dp)).padding(4.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp)) {
            StudioPage.entries.forEach { target ->
                IconButton(target.glyph, target.label, page == target, size = 40) { goToPage(target) }
            }
        }
        IconButton(Glyph.Search, "Search", size = 40, action = search)
    }
}

@Composable
internal fun Rule(vertical: Boolean = false) {
    Box((if (vertical) Modifier.fillMaxHeight().width(1.dp) else Modifier.fillMaxWidth().height(1.dp)).background(StudioTheme.current.line))
}
