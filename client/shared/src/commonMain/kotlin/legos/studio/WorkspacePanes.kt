package legos.studio

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.*
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@Composable
internal fun WorkspaceTree(
    state: StudioState, addSpace: () -> Unit, addRepository: () -> Unit, newSession: () -> Unit,
    openTab: (StudioTab) -> Unit, modifier: Modifier, search: () -> Unit,
) {
    val c = StudioTheme.current
    var agentsOpen by remember { mutableStateOf(true) }
    Column(modifier.fillMaxHeight().verticalScroll(rememberScrollState())) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(Modifier.weight(1f).height(32.dp).clip(studioControl).background(c.header)
                    .border(1.dp, c.line, studioControl).clickable(role = Role.Button, onClick = search).padding(horizontal = 9.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    LineIcon(Glyph.Search, c.muted, 14)
                    StudioLabel("Search", 12, c.muted, modifier = Modifier.weight(1f))
                    StudioLabel("⌘K", 10, c.muted, code = true)
                }
                IconButton(Glyph.Plus, "New session", selected = true, size = 32, primary = true, action = newSession)
            }
            state.needs.forEach { approval ->
                Row(Modifier.fillMaxWidth().clip(studioControl).background(c.warnSurface).border(1.dp, c.warnBorder, studioControl)
                    .clickable(role = Role.Button) { state.action { state.lookupPermission(approval) } }.padding(7.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                    LineIcon(Glyph.Warning, c.warn, 14)
                    StudioLabel("${agentName(state, approval.text("agent_id"))} needs approval", 12, c.warn, lines = 1,
                        modifier = Modifier.weight(1f))
                    StudioLabel("1", 10, c.warn, code = true)
                }
            }
        }
        Rule()
        Column(Modifier.padding(horizontal = 11.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                TreeHeading("Agents", agentsOpen, Modifier.weight(1f)) { agentsOpen = !agentsOpen }
                if (state.agents.isNotEmpty()) {
                    Box {
                        var choosing by remember { mutableStateOf(false) }
                        IconButton(Glyph.Plus, "Open agent chat", size = 24) { choosing = true }
                        if (choosing) StudioPopover(Alignment.BottomEnd, { choosing = false }) {
                            state.agents.forEach { agent ->
                                TreeItem(Glyph.Agent, agent.text("name"), agent.text("role"), agent = agent) {
                                    choosing = false
                                    openTab(agent.agentTab())
                                }
                            }
                        }
                    }
                }
            }
            if (agentsOpen) state.agents.forEach { agent ->
                TreeItem(Glyph.Agent, agent.text("name"), agent.text("role").ifBlank { "Direct chat" },
                    state.active?.id == agent.id(), agent = agent) { openTab(agent.agentTab()) }
            }
            Spacer(Modifier.height(5.dp))
            Rule()
            Spacer(Modifier.height(5.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                StudioLabel("Spaces & repos", 11, c.muted, modifier = Modifier.weight(1f).padding(start = 6.dp))
                IconButton(Glyph.Plus, "Add space", size = 24, action = addSpace)
            }
            state.spaces.forEach { space ->
                val selected = state.selectedSpace == space.id()
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Row(Modifier.weight(1f).clip(studioControl).clickable(role = Role.Button) { state.selectSpace(space.id()) }
                        .padding(horizontal = 6.dp, vertical = 5.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        val title = space.text("name")
                        Box(Modifier.size(20.dp).background(c.accent, RoundedCornerShape(4.dp)), contentAlignment = Alignment.Center) {
                            StudioLabel(title.take(1).uppercase(), 10, c.surface, bold = true, lines = 1)
                        }
                        StudioLabel(title, 13, bold = selected, lines = 1)
                    }
                    if (selected) IconButton(Glyph.Plus, "Add repository", enabled = !state.busy, size = 24, action = addRepository)
                }
                if (selected) {
                    val tree = state.trees[space.id()]
                    if (tree == null) StudioLabel("Loading space…", 11, c.muted, modifier = Modifier.padding(start = 10.dp))
                    else Column(Modifier.padding(start = 10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        tree.sources.filter { it.text("kind") == "repo" }.forEach { source ->
                            var expanded by remember(source.id()) { mutableStateOf(true) }
                            val worktrees = tree.worktrees.filter { it.text("source_id") == source.id() }
                            Row(Modifier.fillMaxWidth().clip(studioControl).clickable(role = Role.Button) { expanded = !expanded }
                                .padding(horizontal = 3.dp, vertical = 5.dp), horizontalArrangement = Arrangement.spacedBy(5.dp),
                                verticalAlignment = Alignment.CenterVertically) {
                                Chevron(expanded, c.muted, 11)
                                LineIcon(Glyph.Repo, c.muted, 14)
                                StudioLabel(source.text("name"), 12, bold = true, code = true, lines = 1, modifier = Modifier.weight(1f))
                                if (worktrees.isNotEmpty()) StudioLabel(worktrees.size.toString(), 10, c.muted, code = true)
                            }
                            if (expanded) {
                                if (worktrees.none { it.text("branch") == source.text("base_branch") }) {
                                    Row(Modifier.padding(start = 11.dp, top = 3.dp, bottom = 3.dp),
                                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                        LineIcon(Glyph.Branch, c.muted, 13)
                                        StudioLabel(source.text("base_branch"), 11, c.body, code = true, lines = 1)
                                        LineIcon(Glyph.Home, c.muted, 11)
                                    }
                                }
                                worktrees.forEach { worktree ->
                                    WorktreeGroup(state, worktree, tree.sessions.filter { it.text("worktree_id") == worktree.id() }, openTab)
                                }
                            }
                        }
                        tree.sessions.filter { it.text("worktree_id").isEmpty() }.forEach { session ->
                            val tab = session.sessionTab()
                            TreeItem(Glyph.Chat, tab.title, "Research", state.active?.id == tab.id, agent = state.tabAgent(tab), working = tab.id in state.typing) { openTab(tab) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun WorktreeGroup(state: StudioState, worktree: JsonObject, sessions: List<JsonObject>, openTab: (StudioTab) -> Unit) {
    val c = StudioTheme.current
    val selected = sessions.any { it.id() == state.active?.id }
    var expanded by remember(worktree.id()) { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().padding(start = 5.dp).background(if (selected) c.header else c.surface, studioControl)
        .border(1.dp, if (selected) c.strong else Color.Transparent, studioControl).padding(6.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            LineIcon(Glyph.Branch, c.accent, 13)
            StudioLabel(worktree.text("branch"), 11, c.ink, code = true, lines = 1, modifier = Modifier.weight(1f))
        }
        if (sessions.isNotEmpty()) {
            if (sessions.size == 1 || expanded) {
                sessions.forEach { row ->
                    val tab = row.sessionTab()
                    TreeItem(Glyph.Chat, tab.title, selected = state.active?.id == tab.id, agent = state.tabAgent(tab), working = tab.id in state.typing) { openTab(tab) }
                }
            } else {
                Row(Modifier.fillMaxWidth().clip(studioControl).background(c.surface)
                    .border(1.dp, c.line, studioControl).clickable(role = Role.Button) { expanded = true }.padding(5.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    sessions.take(5).forEach { row ->
                        val needs = row.text("needs").toIntOrNull() ?: 0
                        val done = row.text("goal_state") in setOf("met", "done")
                        LineIcon(if (needs > 0) Glyph.Warning else if (done) Glyph.Check else Glyph.Pending,
                            if (needs > 0) c.warn else if (done) c.ok else c.muted, 10)
                        AgentMark(state.tabAgent(row.sessionTab()), 16)
                    }
                    Spacer(Modifier.weight(1f))
                    LineIcon(Glyph.ChevronRight, c.muted, 12)
                }
            }
            if (expanded && sessions.size > 1) {
                TreeHeading("${sessions.size} sessions", true) { expanded = false }
            }
        }
    }
}

@Composable
private fun TreeHeading(label: String, expanded: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Row(modifier.clip(studioControl).clickable(role = Role.Button, onClick = onClick).padding(horizontal = 6.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        StudioLabel(label, 11, StudioTheme.current.muted)
        Chevron(expanded)
    }
}

@Composable
internal fun TreeItem(
    glyph: Glyph, title: String, subtitle: String = "", selected: Boolean = false, agent: JsonObject? = null,
    working: Boolean = false, onClick: () -> Unit,
) {
    val c = StudioTheme.current
    val interaction = remember { MutableInteractionSource() }
    val hover by interaction.collectIsHoveredAsState()
    Row(Modifier.fillMaxWidth().clip(studioControl)
        .background(animateColorAsState(if (selected) c.selected else if (hover) c.hover else Color.Transparent, tween(150)).value)
        .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
        .padding(horizontal = 7.dp, vertical = if (subtitle.isEmpty()) 5.dp else 7.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (agent != null) AgentMark(agent) else LineIcon(glyph, if (selected) c.accent else c.muted, 14)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
            StudioLabel(title, 12, bold = selected || subtitle.isNotEmpty(), lines = 1)
            if (subtitle.isNotEmpty()) StudioLabel(subtitle, 11, c.muted, lines = 1)
        }
        if (working) Spinner(size = 10)
    }
}

@Composable
internal fun InspectorTabs(page: InspectorPage, needsApproval: Boolean = false, change: (InspectorPage) -> Unit) {
    Row(Modifier.padding(horizontal = 5.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        val icons = listOf(Glyph.Tree, Glyph.Goal, Glyph.Memory, Glyph.History)
        InspectorPage.entries.forEachIndexed { index, item ->
            IconButton(icons[index], item.label, item == page, size = 28, badge = if (item == InspectorPage.Goal && needsApproval) 1 else 0) { change(item) }
        }
    }
}

@Composable
internal fun Inspector(state: StudioState, tab: StudioTab?, page: InspectorPage, modifier: Modifier, openTab: (StudioTab) -> Unit) {
    val c = StudioTheme.current
    val space = tab?.space?.ifBlank { state.selectedSpace } ?: state.selectedSpace
    val currentGoals = state.thread.goals.takeIf { state.thread.tabId == tab?.id }.orEmpty()
    var notes by remember(space) { mutableStateOf<List<JsonObject>?>(null) }
    var loadError by remember(page, space) { mutableStateOf("") }
    LaunchedEffect(page, space) {
        try {
            if (page == InspectorPage.Memory && space.isNotBlank()) {
                notes = state.api.items("/memory?scope=space&scope_id=$space")
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            loadError = failure.message ?: "Unable to load this panel"
        }
    }
    Column(modifier.fillMaxHeight()) {
        Row(Modifier.fillMaxWidth().height(38.dp).padding(horizontal = 15.dp), verticalAlignment = Alignment.CenterVertically) {
            StudioLabel(if (page == InspectorPage.Goal) "Goal & Signals" else page.label, 13, bold = true, modifier = Modifier.weight(1f))
            val needs = state.needs.count { it.text("session_id") == tab?.id }
            if (page == InspectorPage.Goal && needs > 0) StudioLabel("$needs approval${if (needs == 1) "" else "s"}", 11, c.warn)
        }
        Rule()
        if (page == InspectorPage.Explorer) {
            WorktreeExplorer(state, tab, space, Modifier.weight(1f))
            return@Column
        }
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (loadError.isNotBlank()) {
                StudioLabel(loadError, 12, c.warn)
                return@Column
            }
            when (page) {
                InspectorPage.Goal -> {
                    val goal = currentGoals.lastOrNull()
                    if (goal == null) StudioLabel("Goals proposed in this session appear here.", 12, c.muted)
                    else InspectorGoal(state, goal)
                }
                InspectorPage.Explorer -> Unit
                InspectorPage.History -> {
                    val recent = apiData(space, state.liveRevision) { state.searchHistory(space = space) }
                    recent.value.orEmpty().forEach { saved ->
                        TreeItem(Glyph.Chat, saved.title, selected = saved == tab) { openTab(saved) }
                    }
                    if (recent.value.orEmpty().isEmpty()) DataState(recent, "No sessions yet.")
                }
                InspectorPage.Memory -> {
                    if (notes.orEmpty().isEmpty()) StudioLabel(if (notes == null) "Loading memory…" else "No saved space memory yet.", 12, c.muted)
                    notes.orEmpty().forEach { note ->
                        StudioLabel(note.text("title"), 13, bold = true)
                        StudioLabel(note.text("body"), 12, c.body)
                        Rule()
                    }
                }
            }
        }
    }
}

@Composable
private fun InspectorGoal(state: StudioState, goal: JsonObject) {
    val c = StudioTheme.current
    val data = apiData(goal.id(), state.liveRevision) { state.api.get("/goals/${goal.id()}/cost").value }
    val cost = data.value
    val tokens = cost?.text("tokens").orEmpty()
    val limit = goal.value("limits").text("tokens").toFloatOrNull()
    val checks = goal.rows("checks")
    val issues = goal.rows("issues")
    StudioLabel(goal.text("title"), 14, bold = true)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        StudioLabel(goal.text("state").human(), 12, c.accent, modifier = Modifier.weight(1f))
        if (tokens.isNotEmpty()) StudioLabel("$tokens tokens", 11, c.muted, code = true)
    }
    val used = tokens.toFloatOrNull()
    if (limit != null && limit > 0f && used != null) {
        Box(Modifier.fillMaxWidth().height(6.dp).background(c.header, studioControl)) {
            Box(Modifier.fillMaxWidth(animateFloatAsState((used / limit).coerceIn(0f, 1f), tween(300)).value).fillMaxHeight().background(c.accentFill, studioControl))
        }
    }
    if (checks.isNotEmpty()) {
        StudioLabel("Done when", 12, c.muted)
        checks.forEach { check ->
            val label = checkLabel(check)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val passed = check.text("state") == "passed"
                LineIcon(if (passed) Glyph.Check else Glyph.Pending, if (passed) c.ok else c.muted, 13)
                StudioLabel(label, 12, c.body, modifier = Modifier.weight(1f))
            }
        }
    }
    if (issues.isNotEmpty()) {
        Spacer(Modifier.height(3.dp))
        Rule()
        StudioLabel("Jobs", 12, c.muted)
        issues.forEach { issue ->
            val agent = state.agents.firstOrNull { it.id() == issue.text("agent_id") }
            val status = issue.text("status").ifBlank { issue.text("state") }
            Rule()
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                AgentMark(agent)
                Column(Modifier.weight(1f)) {
                    StudioLabel(issue.text("title"), 12, bold = true)
                    StudioLabel(agent?.text("name").orEmpty(), 11, c.muted)
                }
                StudioLabel(status.human(), 11, if (status == "awaiting_permission") c.warn else c.muted, lines = 1)
            }
        }
    }
    if (cost != null) {
        val split = cost.value("split")
        val people = cost.rows("by_agent")
        val firstToken = people.mapNotNull { it.text("ttft_ms").toDoubleOrNull() }.minOrNull()
        val agentTime = split.text("agents_ms")
        val waiting = split.text("waiting_on_you_ms")
        val tools = split.text("tools_ms")
        Rule()
        StudioLabel("Session signals", 12, c.muted)
        Row(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            Signal("First token", duration(firstToken?.toString().orEmpty()), Modifier.weight(1f))
            Signal("Waited on you", duration(waiting), Modifier.weight(1f), c.warn)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            Signal("Elapsed", duration(cost.text("wall_ms")), Modifier.weight(1f))
            Signal("Tokens", tokens, Modifier.weight(1f))
        }
        val segments = listOf(agentTime to c.accent, waiting to c.warn, tools to c.strong, split.text("idle_ms") to c.line)
            .mapNotNull { (raw, color) -> raw.toFloatOrNull()?.takeIf { it > 0f }?.let { it to color } }
        if (segments.isNotEmpty()) {
            StudioLabel("Where this goal’s time went", 11, c.muted)
            Row(Modifier.fillMaxWidth().height(7.dp).clip(studioControl), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                segments.forEach { (size, color) -> Box(Modifier.weight(size).fillMaxHeight().background(color)) }
            }
            StudioLabel("Agents ${duration(agentTime)}   Waiting ${duration(waiting)}   Tools ${duration(tools)}", 10, c.muted)
        }
        if (people.isNotEmpty()) {
            Rule()
            StudioLabel("Engines", 12, c.muted)
            people.forEach { item ->
                val agent = state.agents.firstOrNull { it.id() == item.text("agent_id") }
                val engine = state.engines.firstOrNull { it.id() == item.text("engine_id") }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    StudioLabel(listOf(agent?.text("name"), engine?.text("name")).filterNotNull().joinToString(" · "),
                        11, c.body, modifier = Modifier.weight(1f), lines = 1)
                    StudioLabel(duration(item.text("ttft_ms")), 10, c.muted, code = true)
                }
            }
        }
    }
}

@Composable
private fun Signal(label: String, value: String, modifier: Modifier, color: Color = StudioTheme.current.ink) {
    val c = StudioTheme.current
    Column(modifier.background(c.header, studioControl).border(1.dp, c.line, studioControl).padding(10.dp)) {
        StudioLabel(label, 11, c.muted)
        StudioLabel(value.ifBlank { "—" }, 12, color, bold = true, code = true)
    }
}

@Composable
internal fun SessionPane(
    state: StudioState, tab: StudioTab, modifier: Modifier, pickAttachment: (suspend (Boolean) -> JsonObject?)?, edit: () -> Unit,
) {
    val c = StudioTheme.current
    val thread = state.thread.takeIf { it.tabId == tab.id }
    val messages = thread?.messages.orEmpty()
    val turns = remember(messages) { conversationGroups(messages) }
    val goals = thread?.goals.orEmpty()
    val list = rememberLazyListState()
    var handoff by remember(tab.id) { mutableStateOf(false) }
    var guardrail by remember(tab.id) { mutableStateOf(false) }
    var writing by remember(tab.id) { mutableStateOf(false) }
    var costGoal by remember(tab.id) { mutableStateOf<String?>(null) }
    val draft = state.drafts[tab.id]?.text.orEmpty()
    val attachments = state.drafts[tab.id]?.attachments.orEmpty()
    val direct = tab.kind == TabKind.Agent
    val readyToSend = (draft.isNotBlank() || attachments.isNotEmpty()) && !state.busy
    val running = !direct && tab.id in state.typing
    val send = {
        if (draft.trim() == "/cost" && goals.isNotEmpty() && attachments.isEmpty()) {
            costGoal = goals.last().id()
            state.edit(tab, "")
        } else state.send(tab)
    }
    val agent = state.tabAgent(tab)
    val engine = state.engines.firstOrNull { it.id() == agent?.text("engine_id") }?.text("name").orEmpty()
    val tree = state.trees[tab.space]
    val worktree = tree?.worktrees?.firstOrNull { it.id() == tab.tree }
    val repo = tree?.sources?.firstOrNull { it.id() == worktree?.text("source_id") }
    val sources = tree?.sources.orEmpty().filter { it.id() == repo?.id() || it.text("kind") in setOf("doc", "link") }
    val approvalPending = state.needs.any { it.text("session_id") == tab.id }
    var wasAtEnd by remember(tab.id) { mutableStateOf(true) }
    // Only messages that arrive after the thread first rendered rise in.
    val seen = remember(tab.id, thread == null) { turns.mapTo(HashSet()) { it.first().id() } }
    LaunchedEffect(list, tab.id) {
        snapshotFlow { !list.canScrollForward to list.isScrollInProgress }.collect { (end, scrolling) ->
            if (scrolling || end) wasAtEnd = end
        }
    }
    LaunchedEffect(tab.id, turns.size, turns.lastOrNull()) {
        val origin = turns.indexOfFirst { turn -> turn.any { it.id() == state.originMessage } }
        if (origin >= 0) list.requestScrollToItem(origin)
        else if (turns.isNotEmpty() && wasAtEnd) list.requestScrollToItem(turns.lastIndex)
    }
    Column(modifier) {
        Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 19.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                StudioLabel(tab.title, 15, bold = true, lines = 1, modifier = Modifier.weight(1f, fill = false))
                val status = when {
                    approvalPending -> "Waiting on your approval"
                    direct -> "Direct · Read only"
                    goals.isNotEmpty() -> "Goal · ${goals.last().text("title")}"
                    else -> "Exploration · no goal"
                }
                StudioLabel("/", 13, c.strong)
                StudioLabel(status, 12, if (approvalPending) c.warn else c.muted, lines = 1, modifier = Modifier.weight(1f, fill = false))
            }
            if (!direct) IconButton(Glyph.Pencil, "Edit session", size = 26, action = edit)
            if (agent != null) AgentMark(agent)
        }
        Rule()
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            if (messages.isEmpty()) {
                StudioLabel(if (thread == null) "Loading conversation…" else
                    if (direct) "Ask about this agent’s skills, memory, or engine."
                    else "Ask a question or describe what you want done.", 13, c.muted, modifier = Modifier.padding(22.dp))
            }
            LazyColumn(Modifier.fillMaxSize().semantics { contentDescription = "Conversation history" }, state = list,
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(21.dp),
                contentPadding = PaddingValues(horizontal = 24.dp, vertical = 24.dp)) {
                items(turns, key = { it.first().id() }) { turn ->
                    val id = turn.first().id()
                    Box(Modifier.widthIn(max = 768.dp).fillMaxWidth().rise(id !in seen)) { ThreadMessage(state, tab, turn, goals) }
                    SideEffect { seen += id }
                }
                if (tab.id in state.typing) item(key = "typing") {
                    Row(Modifier.widthIn(max = 768.dp).fillMaxWidth().rise(),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        AgentMark(agent, 28)
                        StudioLabel(agent?.text("name").orEmpty().ifBlank { "Agent" }, 13, c.ink, bold = true)
                        Spinner()
                        StudioLabel("Working…", 12, c.muted, code = true)
                    }
                }
            }
        }
        Rule()
        BoxWithConstraints(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            val narrow = maxWidth < 480.dp
            val propose = direct && draft.isNotBlank()
            Column(Modifier.widthIn(max = 816.dp).fillMaxWidth()
                .padding(horizontal = if (narrow) 12.dp else 24.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.fillMaxWidth().clip(studioFrame).background(c.surface)
                    .border(1.dp, if (writing) c.accent else c.strong, studioFrame)) {
                    Input(draft, if (direct) "Ask ${tab.title} directly…" else "Ask anything, @ to mention agents…",
                        { state.edit(tab, it) }, Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 10.dp)
                            .onFocusChanged { writing = it.hasFocus }.onPreviewKeyEvent { event ->
                                if (event.type != KeyEventType.KeyDown || event.key != Key.Enter || event.isShiftPressed) false
                                else { if (readyToSend && (!running || approvalPending && attachments.isEmpty())) send(); true }
                            }, multiline = true, framed = false, minLines = if (narrow) 2 else 3)
                    if (attachments.isNotEmpty()) {
                        FlowRow(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, bottom = 10.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            attachments.forEachIndexed { index, attachment ->
                                AttachmentLabel(attachment) { state.removeDraftAttachment(tab, index) }
                            }
                        }
                    }
                    Rule()
                    if (propose && narrow) {
                        Box(Modifier.fillMaxWidth().background(c.header).padding(start = 8.dp, end = 8.dp, top = 4.dp),
                            contentAlignment = Alignment.CenterEnd) {
                            Action("Propose into session", !state.busy) { handoff = true }
                        }
                    }
                    Row(Modifier.fillMaxWidth().background(c.header).padding(horizontal = 8.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        ComposerAttachments(state, tab, sources, pickAttachment)
                        Box {
                            IconButton(Glyph.Review, "Approval policy", selected = guardrail, size = 36) { guardrail = true }
                            if (guardrail) StudioPopover(Alignment.TopStart, { guardrail = false }) {
                                StudioLabel(if (direct) "Read-only agent chat" else "Command approvals", 12, bold = true)
                                StudioLabel(if (direct) "This chat uses the engine’s read-only mode."
                                    else "The engine can request approval before running commands. Saved rules are managed in Settings.", 12, c.muted)
                            }
                        }
                        if (propose && !narrow) Action("Propose into session", !state.busy) { handoff = true }
                        if (engine.isNotEmpty()) SessionModelPicker(state, tab, engine, running, Modifier.weight(1f))
                        else Spacer(Modifier.weight(1f))
                        if (running && !(approvalPending && readyToSend && attachments.isEmpty())) {
                            IconButton(Glyph.Stop, "Stop turn", selected = true, size = 40, primary = true) { state.stop(tab) }
                        } else {
                            IconButton(Glyph.Send, "Send message", selected = true, enabled = readyToSend, size = 40, primary = true, action = send)
                        }
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (direct) {
                        AgentMark(agent, 16)
                        StudioLabel("Direct · ${tab.title}", 11, c.muted, code = true, lines = 1)
                    } else if (repo == null) {
                        StudioLabel("Research space · no worktree", 11, c.muted, code = true, lines = 1)
                    } else {
                        LineIcon(Glyph.Repo, c.muted, 13)
                        StudioLabel(repo.text("name"), 11, c.muted, code = true, lines = 1)
                        LineIcon(Glyph.Branch, c.accent, 13)
                        StudioLabel(worktree?.text("branch").orEmpty(), 11, c.muted, code = true, lines = 1)
                        if (worktree?.flag("external") == true) StudioLabel("Active checkout", 11, c.muted, lines = 1)
                    }
                }
            }
        }
    }
    costGoal?.let { id ->
        StudioModal("Goal cost", { costGoal = null }) { GoalDiagnostics(state, id) }
    }
    if (handoff) HandoffDialog(state, { handoff = false }) { destination ->
        handoff = false
        state.send(tab, destination)
    }
}

@Composable
private fun ComposerAttachments(
    state: StudioState, tab: StudioTab, sources: List<JsonObject>, pickAttachment: (suspend (Boolean) -> JsonObject?)?,
) {
    val c = StudioTheme.current
    var open by remember(tab.id) { mutableStateOf(false) }
    val interactions = remember { MutableInteractionSource() }
    val hovered by interactions.collectIsHoveredAsState()
    val focused by interactions.collectIsFocusedAsState()
    Box {
        Row(Modifier.clip(studioControl).background(if (open) c.selected else if (hovered) c.surface else Color.Transparent)
            .then(if (focused) Modifier.border(2.dp, c.accent, studioControl) else Modifier)
            .semantics { contentDescription = if (pickAttachment == null) "Session context" else "Add attachments" }
            .clickable(interactionSource = interactions, indication = null, role = Role.Button) { open = true }
            .heightIn(min = 44.dp).padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            LineIcon(Glyph.Clip, c.accent, 16)
            StudioLabel(if (pickAttachment == null) "Context" else "Attach", 13, c.ink, bold = true, lines = 1)
            Chevron(true, c.muted, 10)
        }
        if (open) StudioPopover(Alignment.TopStart, { open = false }) {
            if (pickAttachment != null) {
                AttachmentMenuRow(Glyph.File, "Add file", "Images, PDFs, and documents", !state.busy) {
                    open = false
                    state.action { pickAttachment(false)?.let { state.attachDraft(tab, it) } }
                }
                AttachmentMenuRow(Glyph.Folder, "Add folder", "Include a folder’s contents", !state.busy) {
                    open = false
                    state.action { pickAttachment(true)?.let { state.attachDraft(tab, it) } }
                }
            }
            if (pickAttachment == null || sources.isNotEmpty()) {
                if (pickAttachment != null) Rule()
                Column(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    StudioLabel("Session context", 12, c.muted, bold = true)
                    if (sources.isEmpty()) StudioLabel("No repository or source attached.", 12, c.muted)
                    sources.forEach { source ->
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            LineIcon(if (source.text("kind") == "repo") Glyph.Repo else Glyph.File, c.muted, 13)
                            StudioLabel(source.text("name"), 12, c.ink, lines = 1)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun AttachmentMenuRow(glyph: Glyph, label: String, detail: String, enabled: Boolean, select: () -> Unit) {
    val c = StudioTheme.current
    val interactions = remember { MutableInteractionSource() }
    val hovered by interactions.collectIsHoveredAsState()
    val focused by interactions.collectIsFocusedAsState()
    Row(Modifier.fillMaxWidth().clip(studioControl).background(if (hovered && enabled) c.hover else c.surface)
        .then(if (focused) Modifier.border(2.dp, c.accent, studioControl) else Modifier)
        .clickable(interactionSource = interactions, indication = null, enabled = enabled, role = Role.Button, onClick = select)
        .heightIn(min = 44.dp).padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.size(30.dp).background(c.selected, studioControl), contentAlignment = Alignment.Center) {
            LineIcon(glyph, if (enabled) c.accent else c.muted, 15)
        }
        Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
            StudioLabel(label, 13, if (enabled) c.ink else c.muted, bold = true)
            StudioLabel(detail, 12, c.muted)
        }
    }
}

private fun conversationGroups(messages: List<JsonObject>): List<List<JsonObject>> {
    val groups = mutableListOf<MutableList<JsonObject>>()
    for (message in messages) {
        val last = groups.lastOrNull()
        val author = message.value("author")
        val toolOnly = message.rows("parts").all { it.text("type") in setOf("tool", "thought") }
        val prior = last?.lastOrNull()
        if (last != null && prior != null && toolOnly && author.text("kind") == "agent" && prior.value("author") == author &&
            prior.rows("parts").all { it.text("type") in setOf("tool", "thought") }) {
            last.add(message)
        } else {
            groups.add(mutableListOf(message))
        }
    }
    return groups
}

@Composable
private fun AttachmentLabel(attachment: JsonObject, remove: (() -> Unit)? = null) {
    val c = StudioTheme.current
    val name = attachment.text("name")
    Row(Modifier.widthIn(max = 220.dp).heightIn(min = 32.dp).background(c.header, studioControl).border(1.dp, c.line, studioControl)
        .padding(start = 8.dp, end = if (remove == null) 8.dp else 2.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        LineIcon(if (attachment.text("kind") == "folder") Glyph.Folder else Glyph.File, c.accent, 14)
        StudioLabel(name, 12, c.ink, lines = 1, modifier = Modifier.weight(1f, fill = false))
        if (remove != null) IconButton(Glyph.Close, "Remove $name", size = 28, action = remove)
    }
}

@Composable
private fun SessionModelPicker(state: StudioState, tab: StudioTab, engine: String, running: Boolean, modifier: Modifier) {
    val c = StudioTheme.current
    var open by remember(tab.id, tab.lead, engine) { mutableStateOf(false) }
    var models by remember(tab.id, tab.lead, engine) { mutableStateOf<JsonObject?>(null) }
    var error by remember(tab.id, tab.lead, engine) { mutableStateOf("") }
    val selected = models?.text("current_model_id").orEmpty()
    val items = models?.rows("items").orEmpty()
    val label = items.firstOrNull { it.id() == selected }?.text("name").orEmpty().ifBlank { engine }
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    val hovered by interactions.collectIsHoveredAsState()
    val enabled = !running && !state.busy
    Box(modifier, contentAlignment = Alignment.CenterEnd) {
        Box {
            Row(Modifier.widthIn(max = 126.dp).clip(studioControl)
                .background(if (open) c.selected else if (hovered && enabled) c.surface else Color.Transparent)
                .then(if (focused) Modifier.border(2.dp, c.accent, studioControl) else Modifier)
                .semantics { contentDescription = "Change model" }
                .clickable(interactionSource = interactions, indication = null, enabled = enabled, role = Role.Button) { open = true }
                .heightIn(min = 44.dp).padding(horizontal = 7.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                StudioLabel(label, 12, c.muted, lines = 1, modifier = Modifier.weight(1f, fill = false))
                Chevron(true, c.muted, 10)
            }
            if (open) StudioPopover(Alignment.TopStart, { open = false }) {
                LaunchedEffect(tab.id, tab.lead) {
                    error = ""
                    try {
                        models = state.api.get(tab.modelEndpoint).value
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        error = failure.message ?: "Could not load models"
                    }
                }
                StudioLabel("Model for this chat", 12, bold = true)
                when {
                    error.isNotEmpty() -> StudioLabel(error, 12, c.warn)
                    models == null -> StudioLabel("Loading models…", 12, c.muted)
                    items.isEmpty() -> StudioLabel("This engine doesn't offer model switching.", 12, c.muted)
                    else -> Column(Modifier.heightIn(max = 240.dp).verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        items.forEach { item ->
                            Action(item.text("name").ifBlank { item.id() }, !state.busy,
                                selected = selected == item.id(), modifier = Modifier.fillMaxWidth()) {
                                state.action {
                                    models = state.api.post(tab.modelEndpoint, fields("model_id" to item.id())).value
                                    open = false
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ThreadMessage(state: StudioState, tab: StudioTab, turn: List<JsonObject>, goals: List<JsonObject>) {
    val c = StudioTheme.current
    val message = turn.first()
    val author = message.value("author")
    val user = author.text("kind") == "user"
    val system = author.text("kind") == "system"
    val parts = turn.flatMap { it.rows("parts") }
    val permission = parts.firstOrNull { it.text("card") == "permission" }?.let { state.permissions[it.text("ref")] }
    if (permission != null && permission.text("state") != "pending") {
        PermissionReceipt(state, permission)
        return
    }
    if (system && parts.isNotEmpty() && parts.all { it.text("type") == "text" }) {
        Row(Modifier.fillMaxWidth().padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            Spacer(Modifier.height(1.dp).weight(1f).background(c.line))
            StudioLabel(parts.joinToString(" · ") { it.text("text") }, 12, c.muted, modifier = Modifier.weight(4f, fill = false))
            Spacer(Modifier.height(1.dp).weight(1f).background(c.line))
        }
        return
    }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val bubble = maxWidth * 0.78f
        Row(Modifier.fillMaxWidth(), horizontalArrangement = if (user) Arrangement.End else Arrangement.Start) {
            Column(Modifier.then(if (user) Modifier.widthIn(max = bubble).clip(studioFrame).background(c.header)
                .border(1.dp, c.line, studioFrame).padding(horizontal = 15.dp, vertical = 8.dp) else Modifier.fillMaxWidth()),
                verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (!user) {
                    val actor = author.text("agent_id").ifBlank { permission?.text("agent_id").orEmpty() }
                    val profile = state.agents.firstOrNull { it.id() == actor } ?: state.tabAgent(tab).takeIf { actor.isEmpty() }
                    val time = message.text("created_at").substringAfter('T', "").take(5)
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        AgentMark(profile, 28)
                        StudioLabel(profile?.text("name").orEmpty().ifBlank { author.text("name").ifBlank { "Agent" } },
                            13, c.ink, bold = true, lines = 1, modifier = Modifier.weight(1f))
                        if (time.isNotEmpty()) StudioLabel(time, 11, c.muted, code = true)
                    }
                }
                Column(if (user) Modifier else Modifier.fillMaxWidth().padding(start = 38.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    val steps = parts.filter { it.text("type") in setOf("tool", "thought") }
                    if (steps.isNotEmpty()) ToolSteps(steps)
                    parts.forEach { part ->
                        when (part.text("type")) {
                            "text" -> if (part.text("text").isNotBlank()) SelectionContainer {
                                if (user) StudioLabel(part.text("text"), 14, c.ink) else ConversationText(part.text("text"))
                            }
                            "attachment" -> AttachmentLabel(part)
                            "card" -> {
                                val ref = part.text("ref")
                                when (part.text("card")) {
                                    "permission" -> state.permissions[ref]?.let { PermissionCard(state, tab, it) }
                                    "goal_proposal", "goal_met" -> goals.find { it.id() == ref }?.let { GoalCard(state, tab, it, part.text("card")) }
                                    "review" -> goals.firstOrNull { goal -> goal.rows("issues").any { it.id() == ref } }?.let { goal ->
                                        val issue = goal.rows("issues").first { it.id() == ref }
                                        ReviewCard(state, tab, goal, issue)
                                    }
                                    "cost" -> goals.find { it.id() == ref }?.let { GoalDiagnostics(state, it.id()) }
                                    "question" -> QuestionCard(state, tab, part, goals)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ToolSteps(steps: List<JsonObject>) {
    val c = StudioTheme.current
    var expanded by remember { mutableStateOf(false) }
    val working = steps.any { it.text("status") in setOf("pending", "in_progress") }
    val failures = steps.count { it.text("status") == "failed" }
    val color = if (failures > 0) c.err else if (working) c.accent else c.ok
    Row(Modifier.clip(studioControl).clickable(role = Role.Button) { expanded = !expanded }.padding(vertical = 3.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (working && failures == 0) Spinner(color) else LineIcon(if (failures > 0) Glyph.Warning else Glyph.Check, color, 12)
        StudioLabel(if (working) "Working · ${steps.size} steps" else "Ran ${steps.size} step${if (steps.size == 1) "" else "s"}",
            11, c.muted, code = true)
        if (failures > 0) StudioLabel("$failures failed", 11, c.err, bold = true)
        Chevron(expanded, c.muted, 12)
    }
    if (expanded) {
        Column(Modifier.fillMaxWidth().clip(studioControl).background(c.header).border(1.dp, c.line, studioControl)) {
            steps.forEachIndexed { index, part ->
                if (index > 0) Rule()
                ToolStep(part)
            }
        }
    }
}

@Composable
private fun ToolStep(part: JsonObject) {
    val c = StudioTheme.current
    val kind = part.text("kind")
    val thought = part.text("type") == "thought"
    val status = part.text("status")
    val failed = status == "failed"
    val output = part.text("output")
    val title = part.text("title").ifBlank { part.text("text") }
    val code = part.text("exit_code")
    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            LineIcon(if (thought) Glyph.Memory else Glyph.Terminal, c.muted, 14)
            StudioLabel(if (thought) "Thought" else if (kind == "execute") "Command" else kind.human().ifBlank { "Tool call" },
                12, c.ink, bold = true, modifier = Modifier.weight(1f))
            if (status.isNotEmpty()) {
                val label = if (failed && code.isNotEmpty()) "Failed · exit $code" else status.human()
                StudioLabel(label, 11, if (failed) c.err else c.muted, bold = failed)
            }
        }
        if (title.isNotEmpty()) SelectionContainer {
            if (kind == "execute") CodeLines(title, "sh") else StudioLabel(title, 12, c.body)
        }
        if (output.isNotEmpty()) {
            Rule()
            SelectionContainer { CodeLines(output, "") }
        }
    }
}

@Composable
private fun PermissionReceipt(state: StudioState, permission: JsonObject) {
    val c = StudioTheme.current
    val option = permission.rows("options").find { it.text("optionId") == permission.text("selected_option_id") }
    val kind = option?.text("kind").orEmpty()
    val allowed = kind.startsWith("allow")
    val label = when {
        permission.text("rule_id").isNotEmpty() -> "Allowed by saved rule"
        allowed -> "Command approved"
        kind.startsWith("reject") -> "Command denied"
        else -> "Approval ${permission.text("outcome").replace('_', ' ')}"
    }
    var expanded by remember(permission.id()) { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().padding(start = 40.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Row(Modifier.clip(studioControl).clickable(role = Role.Button) { expanded = !expanded }.padding(4.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            LineIcon(if (allowed) Glyph.Check else Glyph.Review, if (allowed) c.ok else c.muted, 13)
            StudioLabel("$label · ${agentName(state, permission.text("agent_id"))}", 11, c.muted)
            Chevron(expanded, c.muted, 12)
        }
        if (expanded) {
            val command = permission.value("tool_call").value("rawInput").text("command")
            StudioLabel(command.ifBlank { permissionTitle(permission) }, 12, c.body, code = true)
        }
    }
}

private fun agentName(state: StudioState, id: String) = state.agents.find { it.id() == id }?.text("name") ?: "Agent"
private fun permissionTitle(approval: JsonObject) = approval.value("tool_call").text("title").ifBlank { "Open approval" }
internal fun checkLabel(check: JsonObject): String {
    val spec = check.value("spec")
    return check.text("name").ifBlank {
        when (check.text("kind")) {
            "command" -> spec.text("run")
            "http" -> spec.text("url")
            "review" -> "Review" + spec.text("agent").takeIf { it.isNotBlank() }?.let { " by $it" }.orEmpty()
            else -> ""
        }.ifBlank { check.text("kind").human() }
    }
}

internal fun String.human() = replace('_', ' ').replaceFirstChar { it.uppercase() }

@Composable
private fun Card(title: String, warning: Boolean = false, body: @Composable ColumnScope.() -> Unit) {
    val c = StudioTheme.current
    val cardShape = RoundedCornerShape(12.dp)
    Column(Modifier.fillMaxWidth().clip(cardShape).background(if (warning) c.warnSurface else c.surface)
        .border(1.dp, if (warning) c.warnBorder else c.line, cardShape).padding(15.dp),
        verticalArrangement = Arrangement.spacedBy(9.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            if (warning) LineIcon(Glyph.Warning, c.warn, 16)
            StudioLabel(title, 14, c.ink, bold = true)
        }
        body()
    }
}

@Composable
private fun PermissionCard(state: StudioState, tab: StudioTab, permission: JsonObject) {
    val c = StudioTheme.current
    val pending = permission.text("state") == "pending"
    val title = when {
        pending -> "Allow ${agentName(state, permission.text("agent_id"))} to ${if (permission.value("tool_call").text("kind") == "execute") "run a command" else "continue"}?"
        permission.text("rule_id").isNotBlank() -> "Allowed by saved rule"
        else -> permission.text("outcome").human()
    }
    Card(title, pending) {
        val remember = permission.flag("can_remember")
        val tool = permission.value("tool_call")
        val command = tool.value("rawInput").text("command")
        Row(Modifier.fillMaxWidth().background(c.surface, studioControl).border(1.dp, c.line, studioControl).padding(9.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            LineIcon(Glyph.Terminal, c.muted, 14)
            StudioLabel(if (remember) command else permissionTitle(permission), 12, c.ink, code = true)
        }
        if (pending) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val options = permission.rows("options")
            options.filter { !remember || it.text("kind") != "allow_always" }.forEach { option ->
                val id = option.text("optionId").ifBlank { option.text("option_id") }
                Action(option.text("name").ifBlank { option.text("kind").human() }, id.isNotBlank() && !state.busy,
                    filled = option.text("kind") == "allow_once") {
                    state.action {
                        state.api.post("/permissions/${permission.id()}/answer", fields("option_id" to id))
                        state.refresh(tab)
                    }
                }
                if (remember && id.isNotBlank() && option.text("kind") == "allow_once") {
                    Action("Always allow this command", !state.busy) {
                        state.action {
                            state.api.post("/permissions/${permission.id()}/answer", obj("option_id" to JsonPrimitive(id), "remember" to JsonPrimitive(true)))
                            state.refresh(tab)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun GoalCard(state: StudioState, tab: StudioTab, goal: JsonObject, card: String) {
    val c = StudioTheme.current
    val status = goal.text("state")
    val candidate = goal.value("candidate")
    val origin = goal.value("origin").text("agent_chat_message_id")
    var diagnostics by remember(goal.id(), card) { mutableStateOf(false) }
    Card(goal.text("title")) {
        StudioLabel(goal.text("outcome").ifBlank { status }.human(), 12, c.accent)
        goal.rows("checks").forEach { check ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                StudioLabel(checkLabel(check), 12, c.body, code = check.text("name").isBlank(), lines = 1, modifier = Modifier.weight(1f, fill = false))
                StudioLabel("· ${check.text("state").human()}", 12, if (check.text("state") == "passed") c.ok else c.muted)
            }
        }
        goal.rows("issues").forEach { issue ->
            StudioLabel(issue.text("title"), 12, c.ink, bold = true)
            val report = issue.value("report").text("summary")
            if (report.isNotBlank()) SelectionContainer { StudioLabel(report, 13, c.body) }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (status in listOf("active", "checking", "blocked", "met", "done") && card == "goal_proposal") {
                Action(if (diagnostics) "Hide cost & timeline" else "Cost & timeline") { diagnostics = !diagnostics }
            }
            if (origin.isNotBlank() && card == "goal_proposal") {
                val agent = state.agents.find { it.id() == goal.text("proposed_by") }
                if (agent != null) Action("View agent chat") { state.open(agent.agentTab(), origin) }
            }
            if (status == "proposed") {
                Action("Start goal", !state.busy, filled = true) { state.action { state.goalAction(tab, goal.id(), "start") } }
                Action("Decline", !state.busy) { state.action { state.goalAction(tab, goal.id(), "decline") } }
            }
            if (status == "met" && card == "goal_met") {
                val tree = candidate.text("worktree_id")
                if (tree.isNotEmpty()) Action("View diff") { state.diff(tree, tab.space) }
                val sha = candidate.text("sha")
                if (sha.isEmpty()) Action("Accept result", !state.busy, filled = true) { state.action { state.goalAction(tab, goal.id(), "accept") } }
                else Action("Squash merge", !state.busy, filled = true) {
                    state.action { state.goalAction(tab, goal.id(), "merge", fields("candidate_sha" to sha, "strategy" to "squash")) }
                }
            }
        }
        if (diagnostics) GoalDiagnostics(state, goal.id())
    }
}

@Composable
private fun QuestionCard(state: StudioState, tab: StudioTab, part: JsonObject, goals: List<JsonObject>) {
    val issue = part.text("issue_id")
    val isBlocked = goals.any { goal -> goal.rows("issues").any { it.id() == issue && it.text("status") == "blocked" } }
    var answer by remember(part.text("ref")) { mutableStateOf("") }
    Card(part.text("question")) {
        when {
            part.text("state") == "answered" -> StudioLabel(part.text("answer"), 13)
            part.text("state") == "closed" -> StudioLabel("Question closed", 12)
            else -> {
                val ready = !state.busy && (issue.isBlank() || isBlocked)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    part.list("options").filterIsInstance<JsonPrimitive>().forEach { option ->
                        Action(option.content, ready) { state.action { state.answerQuestion(tab, issue, option.content) } }
                    }
                }
                if (issue.isNotBlank()) {
                    Input(answer, "Answer", { answer = it })
                    Action("Answer and retry", ready && answer.isNotBlank()) { state.action { state.answerQuestion(tab, issue, answer.trim()) } }
                } else {
                    StudioLabel("You can also answer in this chat.", 12, StudioTheme.current.muted)
                }
            }
        }
    }
}

@Composable
private fun ReviewCard(state: StudioState, tab: StudioTab, goal: JsonObject, issue: JsonObject) {
    Card(issue.text("title").ifBlank { "Review" }) {
        val summary = issue.value("report").text("summary")
        if (summary.isNotBlank()) StudioLabel(summary, 13)
        issue.rows("review_notes").forEach { note ->
            StudioLabel(note.text("text"), 13)
            val file = note.text("file")
            val tree = goal.value("candidate").text("worktree_id").ifBlank { tab.tree }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (file.isNotEmpty() && tree.isNotEmpty()) Action("$file:${note.text("line")}") { state.file(tree, tab.space, file, note.text("line").toIntOrNull()) }
                if (note.text("state") == "open") {
                    listOf("fix" to "Ask for a fix", "accept" to "Accept as is").forEach { (action, label) ->
                        Action(label, !state.busy) {
                            state.action { state.goalAction(tab, goal.id(), "review-notes/${note.id()}/resolve", fields("action" to action)) }
                        }
                    }
                }
            }
        }
    }
}
