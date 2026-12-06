package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@Composable
internal fun WorkspaceHome(state: StudioState, openSpace: (String) -> Unit, newSession: () -> Unit, addSpace: () -> Unit) {
    val c = StudioTheme.current
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(25.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp)) {
        Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
            StudioLabel("Workspace", 24, bold = true)
            StudioLabel(if (state.connected) "Connected to Legos" else "Reconnecting to Legos…", 12, c.muted)
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Action("New session", filled = true, onClick = newSession)
            Action("Add space", onClick = addSpace)
        }
        if (state.needs.isNotEmpty()) {
            StudioLabel("Needs your approval", 15, c.warn, bold = true)
            state.needs.forEach { approval ->
                Action(permissionTitle(approval)) { state.action { state.lookupPermission(approval) } }
            }
        }
        if (state.questions.isNotEmpty()) {
            StudioLabel("Questions", 15, c.warn, bold = true)
            state.questions.forEach { question ->
                Action(question.text("question")) { state.action { state.lookupPermission(question) } }
            }
        }
        StudioLabel("Spaces", 15, bold = true)
        state.spaces.forEach { space ->
            TreeItem(Glyph.Tree, space.text("name"), space.text("description")) { openSpace(space.id()) }
        }
    }
}

@Composable
internal fun WorkspaceTree(
    state: StudioState, addSpace: () -> Unit, addRepository: () -> Unit, newSession: () -> Unit,
    openTab: (StudioTab) -> Unit,
    modifier: Modifier, search: () -> Unit,
) {
    val c = StudioTheme.current
    var agentsOpen by remember { mutableStateOf(true) }
    Column(modifier.fillMaxHeight().verticalScroll(rememberScrollState()).padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Action("Search", modifier = Modifier.weight(1f), onClick = search)
            IconButton(Glyph.Plus, "New session", selected = true, action = newSession)
        }
        state.needs.forEach { approval ->
            Row(Modifier.fillMaxWidth().clip(studioControl).background(c.warnSurface)
                .clickable(role = Role.Button) { state.action { state.lookupPermission(approval) } }.padding(8.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                LineIcon(Glyph.Goal, c.warn)
                StudioLabel("${agentName(state, approval.text("agent_id"))} needs approval", 11, c.warn, lines = 1)
            }
        }
        Spacer(Modifier.height(5.dp))
        TreeHeading(if (agentsOpen) "Agents ▾" else "Agents ▸") { agentsOpen = !agentsOpen }
        if (agentsOpen) state.agents.forEach { agent ->
            TreeItem(Glyph.Agent, agent.text("name"), "Direct chat", state.active?.id == agent.id()) { openTab(agent.agentTab()) }
        }
        Rule()
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            StudioLabel("Spaces & repos", 12, c.muted, modifier = Modifier.weight(1f).padding(start = 6.dp))
            IconButton(Glyph.Plus, "Add space", action = addSpace)
        }
        state.spaces.forEach { space ->
            val selected = state.selectedSpace == space.id()
            TreeItem(Glyph.Tree, space.text("name"), selected = selected) { state.selectSpace(space.id()) }
            if (selected) {
                Action("Add repository", !state.busy, modifier = Modifier.padding(start = 10.dp), onClick = addRepository)
                val tree = state.trees[space.id()]
                if (tree == null) StudioLabel("Loading space…", 11, c.muted)
                else Column(Modifier.padding(start = 10.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    tree.sources.filter { it.text("kind") == "repo" }.forEach { source ->
                        var expanded by remember(source.id()) { mutableStateOf(true) }
                        TreeItem(Glyph.Tree, source.text("name"), source.text("base_branch")) { expanded = !expanded }
                        if (expanded) tree.worktrees.filter { it.text("source_id") == source.id() }.forEach { worktree ->
                            Column(Modifier.padding(start = 12.dp)) {
                                StudioLabel(worktree.text("branch"), 11, c.muted, code = true,
                                    modifier = Modifier.padding(vertical = 4.dp), lines = 1)
                                tree.sessions.filter { it.text("worktree_id") == worktree.id() }.forEach { session ->
                                    TreeItem(Glyph.Chat, session.text("title"), selected = state.active?.id == session.id()) { openTab(session.sessionTab()) }
                                }
                            }
                        }
                    }
                    tree.sessions.filter { it.text("worktree_id").isEmpty() }.forEach { session ->
                        TreeItem(Glyph.Chat, session.text("title"), "No worktree", state.active?.id == session.id()) { openTab(session.sessionTab()) }
                    }
                    if (tree.sessions.isEmpty()) Action("New session", onClick = newSession)
                }
            }
        }
    }
}

@Composable
internal fun TreeHeading(label: String, onClick: () -> Unit) {
    StudioLabel(label, 12, StudioTheme.current.muted, modifier = Modifier.fillMaxWidth().clip(studioControl)
        .clickable(role = Role.Button, onClick = onClick).padding(horizontal = 6.dp, vertical = 5.dp))
}

@Composable
internal fun TreeItem(glyph: Glyph, title: String, subtitle: String = "", selected: Boolean = false, onClick: () -> Unit) {
    val c = StudioTheme.current
    Row(Modifier.fillMaxWidth().clip(studioControl).background(if (selected) c.selected else c.surface)
        .clickable(role = Role.Button, onClick = onClick).padding(horizontal = 7.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.size(23.dp).clip(RoundedCornerShape(5.dp)).background(c.selected), contentAlignment = Alignment.Center) {
            LineIcon(glyph, if (selected || glyph == Glyph.Agent) c.accent else c.body)
        }
        Column(Modifier.weight(1f)) {
            StudioLabel(title, 12, bold = selected, lines = 1)
            if (subtitle.isNotBlank()) StudioLabel(subtitle, 11, c.muted, lines = 1)
        }
    }
}

@Composable
internal fun InspectorTabs(page: InspectorPage, change: (InspectorPage) -> Unit) {
    Row(Modifier.padding(horizontal = 5.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        val icons = listOf(Glyph.Tree, Glyph.Goal, Glyph.Memory, Glyph.History)
        InspectorPage.entries.forEachIndexed { index, item ->
            IconButton(icons[index], item.label, item == page, size = 28) { change(item) }
        }
    }
}

@Composable
internal fun Inspector(state: StudioState, tab: StudioTab?, page: InspectorPage, modifier: Modifier, openTab: (StudioTab) -> Unit) {
    val c = StudioTheme.current
    val worktree = tab?.tree.orEmpty()
    val space = tab?.space?.ifBlank { state.selectedSpace } ?: state.selectedSpace
    val currentGoals = state.thread.goals.takeIf { state.thread.tabId == tab?.id }.orEmpty()
    var directory by remember(worktree) { mutableStateOf("") }
    var files by remember(worktree, directory) { mutableStateOf<List<JsonObject>?>(null) }
    var notes by remember(space) { mutableStateOf<List<JsonObject>?>(null) }
    var loadError by remember(page, space, worktree, directory) { mutableStateOf("") }
    LaunchedEffect(page, space, worktree, directory) {
        try {
            when {
                page == InspectorPage.Explorer && worktree.isNotBlank() ->
                    files = state.api.get("/worktrees/$worktree/files?path=${state.api.path(directory)}").value.rows("entries")
                page == InspectorPage.Memory && space.isNotBlank() ->
                    notes = state.api.items("/memory?scope=space&scope_id=$space")
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            loadError = failure.message ?: "Unable to load this panel"
        }
    }
    Column(modifier.fillMaxHeight().verticalScroll(rememberScrollState()).padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(9.dp)) {
        StudioLabel(if (page == InspectorPage.Goal) "Goal & signals" else page.label, 14, bold = true)
        Rule()
        if (loadError.isNotBlank()) {
            StudioLabel(loadError, 12, c.warn)
            return@Column
        }
        when (page) {
            InspectorPage.Goal -> {
                if (currentGoals.isEmpty()) StudioLabel("Goals proposed in this session appear here.", 12, c.muted)
                currentGoals.forEach { goal ->
                    StudioLabel(goal.text("title"), 14, bold = true)
                    StudioLabel(goal.text("state").human(), 12, c.accent)
                    goal.rows("issues").forEach { issue ->
                        StudioLabel(issue.text("title"), 12, c.body)
                        StudioLabel(issue.text("status").ifBlank { issue.text("state") }.human(), 11, c.muted)
                    }
                    Rule()
                }
            }
            InspectorPage.Explorer -> {
                if (worktree.isBlank()) StudioLabel("Open a session with a worktree to browse files.", 12, c.muted)
                else if (files == null) StudioLabel("Loading files…", 12, c.muted)
                else {
                    if (directory.isNotEmpty()) TreeItem(Glyph.Left, directory, "Parent directory") { directory = directory.substringBeforeLast('/', "") }
                    files.orEmpty().forEach { entry ->
                        val name = entry.text("name")
                        val child = if (directory.isEmpty()) name else "$directory/$name"
                        val folder = entry.text("kind") == "dir"
                        TreeItem(if (folder) Glyph.Tree else Glyph.File, name) {
                            if (folder) directory = child else if (tab != null) state.file(worktree, space, child)
                        }
                    }
                    if (files.orEmpty().isEmpty()) StudioLabel("This directory has no files.", 12, c.muted)
                }
            }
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

@Composable
internal fun Editor(state: StudioState, tab: StudioTab) {
    val c = StudioTheme.current
    var content by remember(tab) { mutableStateOf<String?>(null) }
    var error by remember(tab) { mutableStateOf("") }
    LaunchedEffect(tab) {
        try {
            if (tab.kind == TabKind.Diff) {
                val reply = state.api.get("/worktrees/${tab.tree}/diff").value
                content = reply.rows("files").joinToString("\n") { it.text("patch") }.ifEmpty { "No changes from the base." }
            } else {
                content = state.api.get("/worktrees/${tab.tree}/file?path=${state.api.path(tab.path)}").value.text("content")
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            error = failure.message ?: "Could not read the file"
        }
    }
    Column(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxWidth().background(c.header).padding(vertical = 9.dp, horizontal = 15.dp)) {
            StudioLabel(tab.path.ifBlank { tab.title }, 13, bold = true, code = true)
            StudioLabel("Read only", 11, c.muted)
        }
        Rule()
        if (error.isNotBlank()) StudioLabel(error, color = c.warn, modifier = Modifier.padding(16.dp))
        val lines = remember(content) { content?.lines().orEmpty() }
        if (content == null && error.isBlank()) StudioLabel("Loading file…", color = c.muted, modifier = Modifier.padding(16.dp))
        val scroll = rememberLazyListState()
        LaunchedEffect(tab, lines.size) {
            tab.line?.takeIf { it in 1..lines.size }?.let { scroll.scrollToItem(it - 1) }
        }
        SelectionContainer {
            LazyColumn(Modifier.fillMaxSize().padding(12.dp), state = scroll) {
                items(lines.size) { index ->
                    val text = lines[index]
                    val color = when {
                        tab.kind != TabKind.Diff -> c.ink
                        text.startsWith('+') -> c.ok
                        text.startsWith('-') -> c.warn
                        text.startsWith("@@") -> c.accent
                        else -> c.ink
                    }
                    Row(Modifier.fillMaxWidth().background(if (tab.line == index + 1) c.selected else c.surface),
                        horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                        if (tab.kind == TabKind.File) StudioLabel((index + 1).toString(), 11, c.muted, code = true, modifier = Modifier.width(40.dp))
                        StudioLabel(text, 12, color, code = true)
                    }
                }
            }
        }
    }
}

@Composable
internal fun SessionPane(state: StudioState, tab: StudioTab, modifier: Modifier) {
    val c = StudioTheme.current
    val thread = state.thread.takeIf { it.tabId == tab.id }
    val messages = thread?.messages.orEmpty()
    val goals = thread?.goals.orEmpty()
    val list = rememberLazyListState()
    var handoff by remember(tab.id) { mutableStateOf(false) }
    var costGoal by remember(tab.id) { mutableStateOf<String?>(null) }
    val draft = state.drafts[tab.id]?.text.orEmpty()
    var wasAtEnd by remember(tab.id) { mutableStateOf(true) }
    LaunchedEffect(list, tab.id) {
        snapshotFlow { !list.canScrollForward to list.isScrollInProgress }.collect { (end, scrolling) ->
            if (scrolling || end) wasAtEnd = end
        }
    }
    LaunchedEffect(tab.id, messages.size, messages.lastOrNull()) {
        val origin = messages.indexOfFirst { it.id() == state.originMessage }
        if (origin >= 0) list.scrollToItem(origin)
        else if (messages.isNotEmpty() && wasAtEnd) list.requestScrollToItem(messages.lastIndex)
    }
    Column(modifier) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 17.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            StudioLabel(tab.title, 15, bold = true, lines = 1, modifier = Modifier.weight(1f))
            StudioLabel(if (tab.kind == TabKind.Agent) "Direct · Read only" else if (tab.tree.isBlank()) "No worktree" else "Session chat", 11, c.muted)
        }
        Rule()
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            if (messages.isEmpty()) {
                StudioLabel(if (thread == null) "Loading conversation…" else
                    if (tab.kind == TabKind.Agent) "Ask about this agent’s skills, memory, or engine."
                    else "Ask a question or describe what you want done.", color = c.muted, modifier = Modifier.padding(22.dp))
            }
            LazyColumn(Modifier.widthIn(max = 760.dp).fillMaxHeight().fillMaxWidth(), state = list,
                verticalArrangement = Arrangement.spacedBy(13.dp), contentPadding = PaddingValues(horizontal = 18.dp, vertical = 15.dp)) {
                items(messages, key = { it.id() }) { message ->
                    ThreadMessage(state, tab, message, goals)
                }
            }
        }
        Rule()
        Column(Modifier.fillMaxWidth().padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Input(draft, if (tab.kind == TabKind.Agent) "Ask ${tab.title} directly…" else "Ask anything, @ to mention agents…",
                { state.edit(tab, it) }, multiline = true)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                Action("Send", draft.isNotBlank() && !state.busy, filled = true) {
                    if (draft.trim() == "/cost" && goals.isNotEmpty()) {
                        costGoal = goals.last().id()
                        state.edit(tab, "")
                    } else state.send(tab)
                }
                if (tab.kind == TabKind.Session) {
                    Action("Stop turn", !state.busy) { state.action { state.api.post("/sessions/${tab.id}/stop"); state.refresh(tab) } }
                } else {
                    Action("Propose into session", draft.isNotBlank() && !state.busy) { handoff = true }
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
private fun ThreadMessage(state: StudioState, tab: StudioTab, message: JsonObject, goals: List<JsonObject>) {
    val c = StudioTheme.current
    val author = message.value("author")
    val user = author.text("kind") == "user"
    val agent = author.text("kind") == "agent"
    val parts = message.rows("parts")
    Column(Modifier.fillMaxWidth(), horizontalAlignment = if (user) Alignment.End else Alignment.Start) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            if (agent) LineIcon(Glyph.Agent, c.accent)
            StudioLabel(if (user) "You" else if (agent) agentName(state, author.text("agent_id")) else "Legos", 12, bold = true)
            StudioLabel(message.text("created_at").substringAfter('T', "").take(5), 11, c.muted, code = true)
        }
        Column(Modifier.then(if (user) Modifier.clip(studioControl).background(c.header).border(1.dp, c.line, studioControl) else Modifier)
            .padding(horizontal = if (user) 11.dp else 0.dp, vertical = 5.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
            val steps = parts.filter { it.text("type") in setOf("tool", "thought") }
            if (steps.isNotEmpty()) {
                var stepsOpen by remember(message.id()) { mutableStateOf(false) }
                Action(if (stepsOpen) "Hide steps" else "Ran ${steps.size} step${if (steps.size == 1) "" else "s"}") { stepsOpen = !stepsOpen }
                if (stepsOpen) steps.forEach { part ->
                    StudioLabel(part.text("title").ifBlank { part.text("text") }, 12, c.muted, code = part.text("type") == "tool")
                }
            }
            parts.forEach { part ->
                when (part.text("type")) {
                    "text" -> SelectionContainer { StudioLabel(part.text("text"), 14, c.body) }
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

private fun agentName(state: StudioState, id: String) = state.agents.find { it.id() == id }?.text("name") ?: "Agent"
private fun permissionTitle(approval: JsonObject) = approval.value("tool_call").text("title").ifBlank { "Open approval" }
internal fun String.human() = replace('_', ' ').replaceFirstChar { it.uppercase() }

@Composable
private fun Card(title: String, warning: Boolean = false, body: @Composable ColumnScope.() -> Unit) {
    val c = StudioTheme.current
    Column(Modifier.fillMaxWidth().clip(studioControl).background(if (warning) c.warnSurface else c.header)
        .border(1.dp, c.line, studioControl).padding(12.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
        StudioLabel(title, 13, if (warning) c.warn else c.ink, bold = true)
        body()
    }
}

@Composable
private fun PermissionCard(state: StudioState, tab: StudioTab, permission: JsonObject) {
    val c = StudioTheme.current
    val pending = permission.text("state") == "pending"
    val title = when {
        pending -> "Allow ${agentName(state, permission.text("agent_id"))} to continue?"
        permission.text("rule_id").isNotBlank() -> "Allowed by saved rule"
        else -> permission.text("outcome").human()
    }
    Card(title, pending) {
        val remember = permission.flag("can_remember")
        val tool = permission.value("tool_call")
        val command = tool.value("rawInput").text("command")
        StudioLabel(if (remember) command else permissionTitle(permission), 12, c.body, code = true)
        if (pending) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val options = permission.rows("options")
            val once = options.firstOrNull { it.text("kind") == "allow_once" }?.text("optionId").orEmpty()
            options.filter { !remember || it.text("kind") != "allow_always" }.forEach { option ->
                val id = option.text("optionId").ifBlank { option.text("option_id") }
                Action(option.text("name").ifBlank { option.text("kind").human() }, id.isNotBlank() && !state.busy,
                    filled = option.text("kind") == "allow_once") {
                    state.action {
                        state.api.post("/permissions/${permission.id()}/answer", fields("option_id" to id))
                        state.refresh(tab)
                    }
                }
            }
            if (remember && once.isNotBlank()) Action("Always allow this command", !state.busy) {
                state.action {
                    state.api.post("/permissions/${permission.id()}/answer", obj("option_id" to JsonPrimitive(once), "remember" to JsonPrimitive(true)))
                    state.refresh(tab)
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
            StudioLabel("${check.text("name").ifBlank { check.text("kind").human() }} · ${check.text("state").human()}", 12, c.body)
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
