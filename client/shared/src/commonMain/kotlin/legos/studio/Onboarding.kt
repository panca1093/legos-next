package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@Composable
internal fun CenterCard(content: @Composable ColumnScope.() -> Unit) {
    val c = StudioTheme.current
    Box(Modifier.fillMaxSize().background(c.canvas).padding(16.dp), contentAlignment = Alignment.Center) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxWidth().verticalScroll(rememberScrollState())
            .background(c.surface, studioFrame).border(1.dp, c.line, studioFrame).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp), content = content)
    }
}

@Composable
internal fun PairScreen(
    transport: DaemonTransport, platform: String, dark: Boolean, toggleTheme: () -> Unit, onPaired: (NodeConnection) -> Unit,
) {
    val c = StudioTheme.current
    var address by remember { mutableStateOf("http://127.0.0.1:7420") }
    var code by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf("") }
    var pending by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    CenterCard {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            StudioLabel("Legos", 23, bold = true, modifier = Modifier.weight(1f))
            IconButton(if (dark) Glyph.Sun else Glyph.Moon, "Switch theme", action = toggleTheme)
        }
        StudioLabel("Pair with your daemon", 17, bold = true)
        StudioLabel("Enter the daemon address and the one-time code printed by factory serve.", color = c.muted)
        Input(address, "Daemon address", { address = it }, editable = !pending)
        Input(code, "Pairing code", { code = it }, editable = !pending)
        if (problem.isNotBlank()) StudioLabel(problem, color = c.warn)
        Action(if (pending) "Pairing…" else "Pair device", !pending && code.isNotBlank() && address.isNotBlank(), filled = true) {
            pending = true
            problem = ""
            scope.launch {
                try {
                    val host = address.trim().trimEnd('/')
                    val result = transport.request(host, "", "/pair", fields("code" to code.trim(),
                        "device_name" to if (platform == "android") "Legos for Android" else "Legos Desktop", "platform" to platform), "")
                    val token = result.value.text("token")
                    check(token.isNotBlank()) { "The daemon did not return a device token" }
                    onPaired(NodeConnection(host, token))
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    problem = failure.message ?: "Pairing failed"
                } finally {
                    pending = false
                }
            }
        }
    }
}

@Composable
internal fun FirstWorkspace(state: StudioState, pickRepository: ((String) -> String?)?) {
    val c = StudioTheme.current
    val existing = remember { state.agents.firstOrNull { it.flag("can_lead") } }
    var step by remember { mutableIntStateOf(if (state.spaces.isEmpty()) 1 else if (existing != null) 3 else 2) }
    var space by remember { mutableStateOf(state.spaces.firstOrNull()?.id().orEmpty()) }
    var spaceName by remember { mutableStateOf("") }
    var repoPath by remember { mutableStateOf("") }
    var attaching by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf(existing?.text("name").orEmpty()) }
    var agent by remember { mutableStateOf(existing) }
    val available = state.engines.filter { it.flag("installed") && it.value("capabilities").flag("read_only_mode") }
    var engine by remember { mutableStateOf(existing?.text("engine_id") ?: available.firstOrNull()?.id().orEmpty()) }
    CenterCard {
        StudioLabel("Legos", 23, bold = true)
        when (step) {
            1 -> {
                StudioLabel("Create your first space", 17, bold = true)
                StudioLabel("Add a repository path or start with a research space.", color = c.muted)
                Input(spaceName, "Space name", { spaceName = it }, editable = space.isEmpty() && !state.busy)
                RepositoryPathField(repoPath, "Repository path (optional)", { repoPath = it }, pickRepository, !state.busy)
                Action("Continue", spaceName.isNotBlank() && !state.busy, filled = true) {
                    state.action {
                        if (space.isEmpty()) space = state.createSpace(spaceName.trim()).id()
                        if (repoPath.isNotBlank()) state.attach(space, repoPath.trim())
                        step = 2
                    }
                }
            }
            2 -> {
                StudioLabel("Name your first agent", 17, bold = true)
                StudioLabel("Your lead agent can propose goals and coordinate work in this space.", color = c.muted)
                Input(name, "Agent name", { name = it }, editable = !state.busy)
                Action("Choose engine", name.isNotBlank() && !state.busy, filled = true) { step = 3 }
            }
            else -> {
                StudioLabel("Test the engine", 17, bold = true)
                StudioLabel("Legos checks the engine before opening your first conversation.", color = c.muted)
                state.engines.forEach { candidate ->
                    val supported = candidate.value("capabilities").flag("read_only_mode")
                    val suffix = if (!candidate.flag("installed")) " · not installed" else if (!supported) " · no read-only mode" else ""
                    Action(candidate.text("name") + suffix,
                        supported && candidate.flag("installed") && agent == null && !state.busy, selected = candidate.id() == engine) {
                        engine = candidate.id()
                    }
                }
                if (available.isEmpty()) StudioLabel("Install an engine that supports read-only agent chat, then refresh this list.", color = c.warn)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (agent == null) Action("Back", !state.busy) { step = 2 }
                    Action("Refresh engines", !state.busy) {
                        state.action {
                            state.load()
                            if (engine.isEmpty()) engine = state.engines.firstOrNull {
                                it.flag("installed") && it.value("capabilities").flag("read_only_mode")
                            }?.id().orEmpty()
                        }
                    }
                    Action(if (state.busy) "Testing…" else "Test & open chat", available.any { it.id() == engine } && !state.busy, filled = true) {
                        state.action {
                            val first = agent ?: state.addFirstAgent(name.trim(), engine).also { agent = it }
                            state.api.post("/engines/$engine/test", fields("agent_id" to first.id(), "space_id" to space))
                            state.selectSpace(space)
                            state.open(first.agentTab())
                            state.load()
                        }
                    }
                }
            }
        }
        if (space.isNotEmpty() && step != 1) {
            Action("Add repository", !state.busy) { attaching = true }
        }
        if (state.problem.isNotBlank()) StudioLabel(state.problem, color = c.warn)
    }
    if (attaching) AddRepositoryDialog(state, space, pickRepository) { attaching = false }
}

@Composable
internal fun StudioModal(title: String, onClose: () -> Unit, body: @Composable ColumnScope.() -> Unit) {
    val c = StudioTheme.current
    Dialog(onDismissRequest = onClose) {
        Column(Modifier.rise().widthIn(max = 560.dp).fillMaxWidth().heightIn(max = 580.dp).shadow(24.dp, studioFrame)
            .verticalScroll(rememberScrollState()).background(c.surface, studioFrame).border(1.dp, c.line, studioFrame).padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                StudioLabel(title, 17, bold = true, modifier = Modifier.weight(1f))
                IconButton(Glyph.Close, "Close", action = onClose)
            }
            body()
        }
    }
}

@Composable
internal fun NewSessionView(
    state: StudioState, addSpace: () -> Unit, addRepository: () -> Unit, onClose: () -> Unit, openTab: (StudioTab) -> Unit,
) {
    val c = StudioTheme.current
    val space = state.selectedSpace
    val tree = state.trees[space]
    var prompt by remember { mutableStateOf("") }
    var source by remember(space) { mutableStateOf("") }
    var branch by remember(source) { mutableStateOf("") }
    var branches by remember(source) { mutableStateOf<List<JsonObject>?>(null) }
    var activeBranch by remember(source) { mutableStateOf("") }
    var branchProblem by remember(source) { mutableStateOf("") }
    var base by remember(source) { mutableStateOf("") }
    var mode by remember(source) { mutableStateOf("branch") }
    var worktree by remember(source) { mutableStateOf("") }
    var lead by remember(space) { mutableStateOf("") }
    val leads = state.agents.filter { agent ->
        val spaces = agent.list("space_ids")
        agent.flag("can_lead") && (spaces.isEmpty() || JsonPrimitive(space) in spaces)
    }
    val repos = tree?.sources.orEmpty().filter { it.text("kind") == "repo" }
    val localBranches = branches.orEmpty().map { it.text("name") }
    val reusable = branches.orEmpty().filter { it.text("worktree_id").isNotEmpty() }
    val defaultBase = repos.firstOrNull { it.id() == source }?.text("base_branch")
    val selectedBase = base.ifEmpty { defaultBase?.takeIf { it in localBranches } ?: localBranches.firstOrNull().orEmpty() }
    val selectedTree = reusable.firstOrNull { it.text("name") == worktree }?.text("worktree_id").orEmpty()
    LaunchedEffect(leads) { if (leads.none { it.id() == lead }) lead = leads.firstOrNull()?.id().orEmpty() }
    LaunchedEffect(source) {
        if (source.isNotEmpty()) {
            try {
                val result = state.api.get("/sources/$source/branches").value
                branches = result.rows("items")
                activeBranch = result.text("current_branch")
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                branchProblem = failure.message ?: "Could not load branches"
            }
        }
    }
    Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 742.dp).fillMaxWidth().padding(horizontal = 30.dp, vertical = 34.dp),
            verticalArrangement = Arrangement.spacedBy(19.dp)) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    StudioLabel("Start a new session", 24, bold = true, modifier = Modifier.weight(1f))
                    IconButton(Glyph.Close, "Close new session", action = onClose)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Action("Add space", onClick = addSpace)
                    Action("Connect repo", space.isNotEmpty(), onClick = addRepository)
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                StudioLabel("Space", 12, c.muted)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    state.spaces.forEach { item ->
                        Action(item.text("name"), selected = item.id() == space) { state.selectSpace(item.id()) }
                    }
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(7.dp)) {
                StudioLabel("Repository or space", 12, c.muted)
                BoxWithConstraints(Modifier.fillMaxWidth()) {
                    val cardWidth = if (maxWidth >= 480.dp) (maxWidth - 8.dp) / 2 else maxWidth
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        repos.forEach { repo ->
                            SessionTarget(repo.text("name"), "Git repository", Glyph.Repo,
                                source == repo.id(), Modifier.width(cardWidth)) { source = repo.id() }
                        }
                        SessionTarget("No worktree", "Research in this space", Glyph.Chat, source.isEmpty(), Modifier.width(cardWidth)) { source = "" }
                    }
                }
            }
            if (source.isNotEmpty()) {
                Column(Modifier.fillMaxWidth().background(c.header, studioFrame).border(1.dp, c.line, studioFrame).padding(15.dp),
                    verticalArrangement = Arrangement.spacedBy(9.dp)) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Action("New worktree", selected = mode == "branch") { mode = "branch" }
                        if (reusable.isNotEmpty()) Action("Reuse worktree", selected = mode == "reuse") { mode = "reuse" }
                        if (activeBranch.isNotEmpty()) Action("Active checkout", selected = mode == "checkout") { mode = "checkout" }
                    }
                    when {
                        branchProblem.isNotEmpty() -> StudioLabel(branchProblem, 12, c.warn)
                        branches == null -> StudioLabel("Loading branches…", 12, c.muted)
                        localBranches.isEmpty() -> StudioLabel("This repository has no local branches.", 12, c.muted)
                        mode == "checkout" -> {
                            StudioLabel(activeBranch, 13, c.ink, bold = true, code = true)
                            StudioLabel("Agent edits apply directly to your local checkout.", 12, c.muted)
                        }
                        mode == "reuse" -> {
                            StudioLabel("Existing worktree", 12, c.muted)
                            SessionBranchPicker("Existing worktree", worktree, reusable.map { it.text("name") }) { worktree = it }
                            StudioLabel("Sessions on this worktree share the same files.", 12, c.muted)
                        }
                        else -> {
                            StudioLabel("Base branch", 12, c.muted)
                            SessionBranchPicker("Base branch", selectedBase, localBranches) { base = it }
                            Input(branch, "New branch name (optional)", { branch = it })
                        }
                    }
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                StudioLabel("Lead agent", 12, c.muted)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    leads.forEach { agent ->
                        Row(Modifier.clip(studioControl).background(if (lead == agent.id()) c.selected else c.surface)
                            .border(1.dp, if (lead == agent.id()) c.accent else c.line, studioControl)
                            .clickable(role = Role.Button) { lead = agent.id() }.padding(horizontal = 9.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            AgentMark(agent, 16)
                            StudioLabel(agent.text("name"), 12, if (lead == agent.id()) c.accent else c.body)
                        }
                    }
                }
                if (leads.isEmpty()) StudioLabel("This space has no available lead agent.", 12, c.warn)
            }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                StudioLabel("What should the team accomplish?", 12, c.muted)
                Input(prompt, "Describe a goal, bug, or question…", { prompt = it }, multiline = true)
            }
            if (state.problem.isNotBlank()) StudioLabel(state.problem, color = c.warn)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                val branchReady = source.isEmpty() || when (mode) {
                    "checkout" -> activeBranch.isNotEmpty()
                    "reuse" -> selectedTree.isNotEmpty()
                    else -> selectedBase.isNotEmpty()
                }
                Action("Start session", lead.isNotEmpty() && space.isNotEmpty() && branchReady && !state.busy, filled = true, darkPrimary = true) {
                    state.action {
                        val tab = state.newSession(space, source, lead, if (source.isEmpty()) "none" else mode,
                            if (mode == "checkout") activeBranch else branch.trim(), selectedBase,
                            if (mode == "reuse") selectedTree else "")
                        openTab(tab)
                        if (prompt.isNotBlank()) {
                            state.edit(tab, prompt)
                            state.submitDraft(tab)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SessionBranchPicker(label: String, value: String, branches: List<String>, choose: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Action(value.ifEmpty { "Choose a branch" }, modifier = Modifier.semantics { contentDescription = label }) { open = true }
        if (open) StudioPopover(Alignment.BottomStart, { open = false }) {
            var filter by remember { mutableStateOf("") }
            if (branches.size > 6) Input(filter, "Filter branches", { filter = it })
            Column(Modifier.fillMaxWidth().heightIn(max = 240.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(4.dp)) {
                branches.filter { it.contains(filter.trim(), ignoreCase = true) }.forEach { name ->
                    Action(name, selected = name == value, modifier = Modifier.fillMaxWidth()
                        .semantics { contentDescription = "Select branch $name" }) {
                        choose(name)
                        open = false
                    }
                }
            }
        }
    }
}

@Composable
private fun SessionTarget(title: String, details: String, glyph: Glyph, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val c = StudioTheme.current
    Row(modifier.heightIn(min = 60.dp).clip(studioFrame).background(if (selected) c.selected else c.surface)
        .border(1.dp, if (selected) c.accent else c.line, studioFrame).clickable(role = Role.Button, onClick = onClick)
        .padding(12.dp), horizontalArrangement = Arrangement.spacedBy(9.dp)) {
        LineIcon(glyph, if (selected) c.accent else c.muted)
        Column {
            StudioLabel(title, 13, bold = true)
            StudioLabel(details, 12, c.muted)
        }
    }
}

@Composable
internal fun AddSpaceDialog(state: StudioState, pickRepository: ((String) -> String?)?, onClose: () -> Unit) {
    val c = StudioTheme.current
    var name by remember { mutableStateOf("") }
    var path by remember { mutableStateOf("") }
    var created by remember { mutableStateOf("") }
    StudioModal("Add space", onClose) {
        Input(name, "Space name", { name = it }, editable = created.isEmpty() && !state.busy)
        RepositoryPathField(path, "Repository path (optional)", { path = it }, pickRepository, !state.busy)
        if (state.problem.isNotBlank()) StudioLabel(state.problem, color = c.warn)
        Action("Add space", name.isNotBlank() && !state.busy, filled = true) {
            state.action {
                if (created.isEmpty()) created = state.createSpace(name.trim()).id()
                if (path.isNotBlank()) state.attach(created, path.trim())
                state.load()
                state.selectSpace(created)
                onClose()
            }
        }
    }
}

@Composable
internal fun AddRepositoryDialog(
    state: StudioState, space: String, pickRepository: ((String) -> String?)?, onClose: () -> Unit,
) {
    var path by remember(space) { mutableStateOf("") }
    StudioModal("Add repository", onClose) {
        RepositoryPathField(path, "Repository path", { path = it }, pickRepository, !state.busy)
        val location = if (pickRepository == null) " on the daemon host" else ""
        StudioLabel("Choose the root of a Git checkout$location.", 12, StudioTheme.current.muted)
        if (state.problem.isNotBlank()) StudioLabel(state.problem, color = StudioTheme.current.warn)
        Action("Connect repository", path.isNotBlank() && !state.busy, filled = true) {
            state.action {
                state.attach(space, path.trim())
                state.loadTree(space)
                onClose()
            }
        }
    }
}

@Composable
private fun RepositoryPathField(
    path: String, hint: String, onChange: (String) -> Unit, pickRepository: ((String) -> String?)?, editable: Boolean,
) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        Input(path, hint, onChange, Modifier.weight(1f), editable = editable)
        if (pickRepository != null) {
            Action("Browse…", editable) { pickRepository(path)?.let(onChange) }
        }
    }
}

@Composable
internal fun SearchDialog(state: StudioState, onClose: () -> Unit, openTab: (StudioTab) -> Unit) {
    var query by remember { mutableStateOf("") }
    val sessions = apiData(query, state.liveRevision) {
        if (query.isNotBlank()) delay(170)
        state.searchHistory(query.trim())
    }
    val agents = state.agents.map { it.agentTab() }.filter { it.title.contains(query.trim(), ignoreCase = true) }
    StudioModal("Find a conversation", onClose) {
        Input(query, "Search sessions or agents", { query = it })
        val matches = agents + sessions.value.orEmpty()
        matches.forEach { tab -> TreeItem(if (tab.kind == TabKind.Agent) Glyph.Agent else Glyph.Chat, tab.title) { openTab(tab) } }
        if (matches.isEmpty()) DataState(sessions, "No matching conversations.")
    }
}

@Composable
internal fun EditSessionDialog(state: StudioState, tab: StudioTab, close: () -> Unit) {
    val tree = state.trees[tab.space]
    val session = tree?.sessions?.firstOrNull { it.id() == tab.id }
    var title by remember(tab.id) { mutableStateOf(tab.title) }
    var lead by remember(tab.id, session?.id()) { mutableStateOf(session?.text("lead_agent_id").orEmpty()) }
    val agents = state.agents.filter {
        val spaces = it.list("space_ids")
        spaces.isEmpty() || JsonPrimitive(tab.space) in spaces
    }
    StudioModal("Edit session", close) {
        Input(title, "Session title", { title = it })
        StudioLabel("Lead agent", 12, StudioTheme.current.muted)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            agents.forEach { agent -> Action(agent.text("name"), selected = lead == agent.id()) { lead = agent.id() } }
        }
        if (state.problem.isNotBlank()) StudioLabel(state.problem, color = StudioTheme.current.warn)
        Action("Save changes", title.isNotBlank() && lead.isNotEmpty() && !state.busy, filled = true) {
            state.action { state.updateSession(tab, title.trim(), lead); close() }
        }
    }
}

@Composable
internal fun HandoffDialog(state: StudioState, onClose: () -> Unit, select: (StudioTab) -> Unit) {
    val c = StudioTheme.current
    var sessions by remember { mutableStateOf<List<JsonObject>?>(null) }
    var error by remember { mutableStateOf("") }
    LaunchedEffect(Unit) {
        try {
            sessions = state.spaces.flatMap { state.api.items("/spaces/${it.id()}/sessions") }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            error = failure.message ?: "Unable to find session chats"
        }
    }
    StudioModal("Propose into a session", onClose) {
        StudioLabel("Choose where the goal proposal should appear.", 12, c.muted)
        sessions.orEmpty().forEach { session ->
            val space = state.spaces.find { it.id() == session.text("space_id") }
            TreeItem(Glyph.Chat, session.text("title"), space?.text("name").orEmpty()) { select(session.sessionTab()) }
        }
        when {
            error.isNotEmpty() -> StudioLabel(error, color = c.warn)
            sessions == null -> StudioLabel("Loading session chats…", color = c.muted)
            sessions.orEmpty().isEmpty() -> StudioLabel("Create a session chat first.", color = c.muted)
        }
    }
}
