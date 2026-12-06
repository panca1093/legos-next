package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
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
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.*
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import androidx.compose.ui.window.PopupPositionProvider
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
    val primary: Color, val onPrimary: Color, val warnBorder: Color, val err: Color, val codeType: Color,
) {
    companion object {
        fun of(dark: Boolean) = if (dark) StudioColors(
            Color(0xff0b0f14), Color(0xff111720), Color(0xff161e29), Color(0xff1c2635),
            Color(0xff222d3d), Color(0xff324156), Color(0xfff1f5f9), Color(0xffcbd5e1), Color(0xff94a3b8),
            Color(0xff14b8a6), Color(0xff14b8a6).copy(alpha = 0.12f), Color(0xff4ade80), Color(0xfffbbf24), Color(0xff28251e),
            Color(0xff14b8a6), Color(0xff020617), Color(0xff854d0e), Color(0xfff87171), Color(0xff60a5fa),
        ) else StudioColors(
            Color(0xfff4f6f8), Color.White, Color(0xfff8fafb), Color(0xfff1f5f7),
            Color(0xffe2e8ee), Color(0xffcbd5df), Color(0xff0f172a), Color(0xff475569), Color(0xff64748b),
            Color(0xff0f766e), Color(0xfff0fdfa), Color(0xff15803d), Color(0xffb45309), Color(0xfffffbeb),
            Color(0xff0f172a), Color.White, Color(0xfffcd34d), Color(0xffb91c1c), Color(0xff2563eb),
        )
    }
}
internal val StudioTheme = staticCompositionLocalOf { StudioColors.of(false) }
internal data class StudioType(val prose: FontFamily, val display: FontFamily, val mono: FontFamily)
internal val StudioTypography = staticCompositionLocalOf {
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
    label: String, enabled: Boolean = true, filled: Boolean = false, modifier: Modifier = Modifier, darkPrimary: Boolean = false,
    onClick: () -> Unit,
) {
    val c = StudioTheme.current
    Box(modifier.clip(studioControl).background(if (filled && enabled) (if (darkPrimary) c.primary else c.accent) else c.surface)
        .border(1.dp, if (enabled) c.line else Color.Transparent, studioControl)
        .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
        .heightIn(min = 34.dp).padding(horizontal = 11.dp, vertical = 6.dp), contentAlignment = Alignment.Center) {
        StudioLabel(label, 12, if (!enabled) c.muted else if (darkPrimary && filled) c.onPrimary else if (filled) c.surface else c.ink, bold = filled)
    }
}

@Composable
internal fun Input(
    value: String, hint: String, onChange: (String) -> Unit, modifier: Modifier = Modifier,
    multiline: Boolean = false, editable: Boolean = true, framed: Boolean = true,
) {
    val c = StudioTheme.current
    BasicTextField(value, onChange, modifier.fillMaxWidth()
        .then(if (framed) Modifier.clip(studioControl).border(1.dp, c.strong, studioControl).background(c.surface) else Modifier)
        .semantics { contentDescription = hint }
        .padding(horizontal = if (framed) 12.dp else 0.dp, vertical = if (framed) 9.dp else 0.dp),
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

@Composable
internal fun IconButton(
    glyph: Glyph, label: String, selected: Boolean = false, enabled: Boolean = true, size: Int = 28,
    primary: Boolean = false, badge: Int = 0, round: Boolean = false, action: () -> Unit,
) {
    val c = StudioTheme.current
    val interactions = remember { MutableInteractionSource() }
    val hovered by interactions.collectIsHoveredAsState()
    val shape = if (round || size >= 36) CircleShape else RoundedCornerShape(6.dp)
    val background = when {
        primary && selected -> if (enabled) c.primary else c.primary.copy(alpha = 0.35f)
        selected -> c.selected
        enabled && hovered -> c.hover
        else -> Color.Transparent
    }
    val foreground = when {
        primary && selected -> c.onPrimary
        !enabled -> c.muted.copy(alpha = 0.4f)
        selected -> c.accent
        hovered -> c.ink
        else -> c.muted
    }
    Box(Modifier.size(size.dp).clip(shape).background(background)
        .semantics { contentDescription = label }
        .clickable(interactionSource = interactions, indication = null, enabled = enabled, role = Role.Button, onClick = action),
        contentAlignment = Alignment.Center,
    ) {
        LineIcon(glyph, foreground, if (size >= 36) 18 else if (size <= 24) 13 else 15)
        if (badge > 0) {
            Box(Modifier.align(Alignment.TopEnd).offset(x = (-2).dp, y = 2.dp)
                .sizeIn(minWidth = 14.dp, minHeight = 14.dp).background(Color(0xffd97706), CircleShape).padding(horizontal = 3.dp),
                contentAlignment = Alignment.Center) {
                StudioLabel(badge.coerceAtMost(99).toString(), 8, Color.White, code = true, lines = 1)
            }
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

private enum class StudioDialog { EditSession, AddSpace, AddRepository, Search }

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
    var newSession by remember { mutableStateOf(false) }
    var page by remember { mutableStateOf(StudioPage.Home) }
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
        val openChat: (StudioTab) -> Unit = { state.open(it); compactPanel = ""; newSession = false; page = StudioPage.Sessions }
        LaunchedEffect(active?.id) {
            compactPanel = ""
            if (active != null) page = StudioPage.Sessions
        }
        val addSession = { newSession = true; page = StudioPage.Sessions; compactPanel = "" }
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
                if (!phone) Rail(
                    dark, page, state.needs.size, state.api.connection.address, state.connected, toggleTheme, goToPage,
                ) { dialog = StudioDialog.Search }
                Column(Modifier.weight(1f).fillMaxHeight().padding(start = if (phone) 7.dp else 0.dp, top = 10.dp, end = 10.dp, bottom = 10.dp)
                    .then(if (home) Modifier else Modifier.clip(studioFrame).background(c.surface).border(1.dp, c.line, studioFrame))) {
                    if (!dataPage && !home) Row(Modifier.fillMaxWidth().height(44.dp).background(c.header), verticalAlignment = Alignment.CenterVertically) {
                        Row(Modifier.then(if (left) Modifier.width(280.dp) else Modifier).padding(horizontal = 9.dp),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                            if (!phone) StudioLabel("Legos", 14, bold = true, modifier = Modifier.padding(start = 4.dp, end = 6.dp))
                            IconButton(Glyph.LeftPanel, "Spaces and agents", left || compactPanel == "spaces") {
                                if (collapsesLeft) compactPanel = if (compactPanel == "spaces") "" else "spaces" else showLeft = !showLeft
                            }
                            if (!phone) {
                                if (left) Spacer(Modifier.weight(1f))
                                IconButton(Glyph.Left, "Previous tab", enabled = state.canGoBack, size = 24) { state.go(-1); page = StudioPage.Sessions }
                                IconButton(Glyph.Right, "Next tab", enabled = state.canGoForward, size = 24) { state.go(1); page = StudioPage.Sessions }
                            }
                        }
                        Rule(vertical = true)
                        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                            state.tabs.forEach { tab ->
                                val selected = tab == active && !newSession
                                Row(Modifier.widthIn(max = 208.dp).height(32.dp).clip(studioControl)
                                    .background(if (selected) c.surface else Color.Transparent)
                                    .border(1.dp, if (selected) c.strong else Color.Transparent, studioControl)
                                    .padding(start = 9.dp, end = 5.dp), verticalAlignment = Alignment.CenterVertically) {
                                    Row(Modifier.weight(1f, fill = false).fillMaxHeight().clickable(role = Role.Tab) { openChat(tab) },
                                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                        if (tab.kind.isChat) AgentMark(state.tabAgent(tab), 16) else LineIcon(Glyph.File, c.accent, 14)
                                        StudioLabel(tab.title, 12, if (selected) c.ink else c.muted, bold = selected, lines = 1)
                                    }
                                    IconButton(Glyph.Close, "Close ${tab.title}", size = 22) { state.close(tab) }
                                }
                            }
                            if (newSession) {
                                Row(Modifier.height(32.dp).background(c.surface, studioControl).border(1.dp, c.strong, studioControl)
                                    .padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                    LineIcon(Glyph.Plus, c.accent, 14)
                                    StudioLabel("New session", 12, bold = true)
                                    IconButton(Glyph.Close, "Close draft tab", size = 22) { newSession = false }
                                }
                            }
                            Box {
                                var newTab by remember { mutableStateOf(false) }
                                IconButton(Glyph.Plus, "New agent tab", selected = newTab) { newTab = true }
                                if (newTab) StudioPopover(Alignment.BottomStart, { newTab = false }) {
                                    StudioLabel("Open a conversation", 11, c.muted, modifier = Modifier.padding(horizontal = 8.dp))
                                    state.agents.forEach { agent ->
                                        TreeItem(Glyph.Agent, agent.text("name"), agent.text("role"), agent = agent) {
                                            openChat(agent.agentTab())
                                            newTab = false
                                        }
                                    }
                                    Action("New session") { newTab = false; addSession() }
                                }
                            }
                        }
                        if (right && !home) Rule(vertical = true)
                        Row(Modifier.then(if (right && !home) Modifier.width(320.dp) else Modifier).padding(horizontal = 8.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            if (right && !home) {
                                InspectorTabs(inspector, state.needs.any { it.text("session_id") == active?.id }) { inspector = it }
                                Spacer(Modifier.weight(1f))
                            }
                            IconButton(Glyph.Panel, "Inspector", right || compactPanel == "inspector",
                                badge = if (!right) state.needs.size else 0) {
                                if (narrow) compactPanel = if (compactPanel == "inspector") "" else "inspector" else showRight = !showRight
                            }
                        }
                    }
                    if (!home) Rule()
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
                                dataPage -> StudioPageContent(state, page, openChat, goToPage)
                                compactPanel == "spaces" -> WorkspaceTree(state, addSpace, addRepository, addSession, openChat, Modifier.fillMaxSize()) { dialog = StudioDialog.Search }
                                compactPanel == "inspector" -> Column(Modifier.fillMaxSize()) {
                                    InspectorTabs(inspector) { inspector = it }
                                    Rule()
                                    Inspector(state, active, inspector, Modifier.weight(1f), openChat)
                                }
                                home -> WorkspaceHome(state, { state.selectSpace(it); page = StudioPage.Sessions }, addSession, addSpace, addRepository)
                                newSession -> NewSessionView(state, addSpace, addRepository, { newSession = false }, openChat)
                                active == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                    Action("New session", filled = true, darkPrimary = true, onClick = addSession)
                                }
                                !active.kind.isChat -> Editor(state, active, openChat)
                                else -> SessionPane(state, active, Modifier.fillMaxSize()) { dialog = StudioDialog.EditSession }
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
            StudioDialog.EditSession -> active?.let { EditSessionDialog(state, it) { dialog = null } }
            StudioDialog.AddSpace -> AddSpaceDialog(state, pickRepository) { dialog = null }
            StudioDialog.AddRepository -> AddRepositoryDialog(state, space, pickRepository) { dialog = null }
            StudioDialog.Search -> SearchDialog(state, { dialog = null }) { openChat(it); dialog = null }
            null -> Unit
        }
    }
}

@Composable
internal fun StudioPopover(
    alignment: Alignment, dismiss: () -> Unit, offset: IntOffset = IntOffset.Zero, content: @Composable ColumnScope.() -> Unit,
) {
    val c = StudioTheme.current
    val position = remember(alignment, offset) {
        object : PopupPositionProvider {
            override fun calculatePosition(anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize): IntOffset {
                val alignEnd = alignment == Alignment.BottomEnd
                val x = (if (alignEnd) anchorBounds.right - popupContentSize.width else anchorBounds.left) + offset.x
                val below = anchorBounds.bottom + 6
                val above = anchorBounds.top - popupContentSize.height - 6
                val y = if (alignment == Alignment.TopStart || below + popupContentSize.height > windowSize.height) above else below
                return IntOffset(
                    x.coerceIn(0, (windowSize.width - popupContentSize.width).coerceAtLeast(0)),
                    (y + offset.y).coerceIn(0, (windowSize.height - popupContentSize.height).coerceAtLeast(0)),
                )
            }
        }
    }
    Popup(popupPositionProvider = position, onDismissRequest = dismiss, properties = PopupProperties(focusable = true)) {
        Column(Modifier.width(240.dp).shadow(9.dp, studioControl).background(c.surface, studioControl)
            .border(1.dp, c.strong, studioControl).padding(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp), content = content)
    }
}

@Composable
private fun Rail(
    dark: Boolean, page: StudioPage, pending: Int, address: String, connected: Boolean,
    toggleTheme: () -> Unit, goToPage: (StudioPage) -> Unit, search: () -> Unit,
) {
    val c = StudioTheme.current
    val group = Modifier.clip(CircleShape).background(c.surface).border(1.dp, c.line, CircleShape).padding(6.dp)
    var account by remember { mutableStateOf(false) }
    Column(Modifier.width(72.dp).fillMaxHeight().padding(vertical = 16.dp), horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.SpaceBetween) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(44.dp).clip(studioFrame)
                .background(Brush.linearGradient(listOf(Color(0xff0f766e), Color(0xff00b7a8))))
                .semantics { contentDescription = "Legos home" }
                .clickable(role = Role.Button) { goToPage(StudioPage.Home) }, contentAlignment = Alignment.Center) {
                StudioLabel("L", 16, Color.White, bold = true)
            }
            Column(group, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                IconButton(Glyph.Sun, "Light theme", !dark, size = 32, primary = true, round = true) { if (dark) toggleTheme() }
                IconButton(Glyph.Moon, "Dark theme", dark, size = 32, primary = true, round = true) { if (!dark) toggleTheme() }
            }
        }
        Column(group, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            StudioPage.entries.filter { it != StudioPage.Issues }.forEach { target ->
                IconButton(target.glyph, target.label, page == target || (page == StudioPage.Issues && target == StudioPage.Metrics),
                    size = 40, primary = true, badge = if (target == StudioPage.Sessions) pending else 0) { goToPage(target) }
            }
        }
        Box {
            Column(group, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                IconButton(Glyph.Search, "Search", size = 36, action = search)
                IconButton(Glyph.Account, "Connection menu", selected = true, size = 36) { account = true }
            }
            if (account) StudioPopover(Alignment.BottomStart, { account = false }, IntOffset(54, -8)) {
                StudioLabel(if (connected) "Connected to Legos" else "Reconnecting to Legos…", 13, bold = true)
                StudioLabel(address, 11, c.muted, code = true)
                Action("Settings") { account = false; goToPage(StudioPage.Settings) }
            }
        }
    }
}

@Composable
internal fun Rule(vertical: Boolean = false) {
    Box((if (vertical) Modifier.fillMaxHeight().width(1.dp) else Modifier.fillMaxWidth().height(1.dp)).background(StudioTheme.current.line))
}
