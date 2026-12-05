package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

internal enum class StudioPage(val label: String, val glyph: Glyph) {
    Home("Home", Glyph.Home), Sessions("Sessions", Glyph.Chat), Agents("Agents", Glyph.Agent),
    Issues("Issue board", Glyph.Goal), Metrics("Metrics", Glyph.History), Settings("Settings", Glyph.Panel),
}

internal data class ApiData<T>(val value: T? = null, val problem: String = "")

@Composable
internal fun <T> apiData(vararg keys: Any?, load: suspend () -> T): ApiData<T> {
    val result by produceState(ApiData<T>(), *keys) {
        try {
            value = ApiData(value = load())
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            value = ApiData(problem = failure.message ?: "Could not load this view")
        }
    }
    return result
}

@Composable
internal fun DataState(data: ApiData<*>, empty: String) {
    val c = StudioTheme.current
    if (data.problem.isNotBlank()) StudioLabel(data.problem, 12, c.warn)
    else StudioLabel(if (data.value == null) "Loading…" else empty, 12, c.muted)
}

@Composable
internal fun StudioPageContent(state: StudioState, page: StudioPage, openTab: (StudioTab) -> Unit) {
    when (page) {
        StudioPage.Agents -> AgentsPage(state, openTab)
        StudioPage.Issues -> IssueBoard(state)
        StudioPage.Metrics -> MetricsPage(state)
        StudioPage.Settings -> SettingsPage(state)
        else -> Unit
    }
}

@Composable
private fun PageHeading(title: String, action: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        StudioLabel(title, 24, bold = true)
        action()
    }
}

@Composable
private fun AgentsPage(state: StudioState, openTab: (StudioTab) -> Unit) {
    val c = StudioTheme.current
    var editing by remember { mutableStateOf<JsonObject?>(null) }
    var stats by remember { mutableStateOf<JsonObject?>(null) }
    LazyColumn(contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { PageHeading("Agents") { Action("Add agent", filled = true) { editing = obj() } } }
        items(state.agents, key = { it.id() }) { agent ->
            Column(Modifier.fillMaxWidth().border(1.dp, c.line, studioFrame).padding(14.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                StudioLabel(agent.text("name"), 16, bold = true)
                val engine = state.engines.firstOrNull { it.id() == agent.text("engine_id") }?.text("name").orEmpty()
                StudioLabel(listOf(agent.text("role"), engine, agent.text("status").human()).filter { it.isNotBlank() }.joinToString(" · "), 12, c.muted)
                if (agent.text("doing").isNotBlank()) StudioLabel(agent.text("doing"), 12, c.accent)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    Action("Message") { openTab(agent.agentTab()) }
                    Action("Stats") { stats = agent }
                    Action("Edit") { editing = agent }
                }
            }
        }
    }
    stats?.let { agent ->
        val data = apiData(agent.id(), state.liveRevision) { state.api.get("/agents/${agent.id()}/stats").value }
        StudioModal("${agent.text("name")} · Last 7 days", { stats = null }) {
            val report = data.value
            if (report == null) DataState(data, "No recent work.")
            else {
                Stat("Issues", report.text("issues"))
                val success = report.text("success_rate").toDoubleOrNull()?.let { "${(it * 100).toInt()}%" }
                Stat("Success", success.orEmpty())
                Stat("Time to first token · p50", duration(report.text("ttft_p50_ms")))
                Stat("Time to first token · p95", duration(report.text("ttft_p95_ms")))
                Stat("Waiting for approval", duration(report.text("waited_ms")))
            }
        }
    }
    editing?.let { agent -> AgentDialog(state, agent, { editing = null }) }
}

@Composable
private fun AgentDialog(state: StudioState, agent: JsonObject, close: () -> Unit) {
    var name by remember { mutableStateOf(agent.text("name")) }
    var role by remember { mutableStateOf(agent.text("role")) }
    var soul by remember { mutableStateOf(agent.text("soul")) }
    var lead by remember { mutableStateOf(agent.flag("can_lead")) }
    var engine by remember { mutableStateOf(agent.text("engine_id").ifBlank { state.engines.firstOrNull { it.flag("installed") }?.id().orEmpty() }) }
    StudioModal(if (agent.id().isBlank()) "Add agent" else "Edit agent", close) {
        Input(name, "Agent name", { name = it })
        Input(role, "Role", { role = it })
        Input(soul, "Instructions (optional)", { soul = it }, multiline = true)
        StudioLabel("Engine", 12, StudioTheme.current.muted)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            state.engines.forEach { candidate ->
                Action(candidate.text("name"), candidate.flag("installed"), filled = candidate.id() == engine) { engine = candidate.id() }
            }
        }
        Action(if (lead) "Can lead goals" else "Can join sessions", filled = lead) { lead = !lead }
        if (state.problem.isNotBlank()) StudioLabel(state.problem, color = StudioTheme.current.warn)
        Action("Save agent", name.isNotBlank() && role.isNotBlank() && engine.isNotEmpty() && !state.busy, filled = true) {
            state.action {
                val input = obj("name" to JsonPrimitive(name.trim()), "role" to JsonPrimitive(role.trim()),
                    "soul" to JsonPrimitive(soul), "engine_id" to JsonPrimitive(engine), "can_lead" to JsonPrimitive(lead))
                if (agent.id().isEmpty()) state.api.post("/agents", input)
                else {
                    val path = "/agents/${agent.id()}"
                    state.api.patch(path, input, state.api.get(path).etag)
                }
                state.load()
                close()
            }
        }
    }
}

@Composable
private fun IssueBoard(state: StudioState) {
    val c = StudioTheme.current
    val space = state.selectedSpace
    var issueId by remember(space) { mutableStateOf("") }
    val board = apiData(space, state.liveRevision) {
        if (space.isBlank()) emptyList() else state.api.items("/spaces/$space/issues")
    }
    val columns = listOf("todo", "in_progress", "in_review", "blocked", "done", "cancelled")
    LazyColumn(contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item {
            PageHeading("Issue board")
            Spacer(Modifier.height(8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                state.spaces.forEach { row -> Action(row.text("name"), filled = row.id() == space) { state.selectSpace(row.id()) } }
            }
        }
        if (board.value.orEmpty().isEmpty()) item { DataState(board, "No issues in this space.") }
        columns.forEach { status ->
            val visible = board.value.orEmpty().filter { it.text("status") == status }
            if (visible.isNotEmpty()) {
                item { StudioLabel("${status.human()} · ${visible.size}", 15, c.muted, bold = true) }
                items(visible, key = { it.id() }) { issue ->
                    val agent = state.agents.find { it.id() == issue.text("agent_id") }?.text("name").orEmpty()
                    TreeItem(Glyph.Goal, issue.text("title"), agent) { issueId = issue.id() }
                }
            }
        }
    }
    if (issueId.isNotBlank()) {
        var comment by remember(issueId) { mutableStateOf("") }
        val data = apiData(issueId, state.liveRevision) {
            coroutineScope {
                val issue = async { state.api.get("/issues/$issueId").value }
                val thread = async { state.api.items("/issues/$issueId/comments") }
                issue.await() to thread.await()
            }
        }
        val issue = data.value?.first
        StudioModal(issue?.text("title") ?: "Issue", { issueId = "" }) {
            if (issue == null) DataState(data, "Issue unavailable.")
            else {
                StudioLabel(issue.text("status").human(), 12, c.accent, bold = true)
                if (issue.text("brief").isNotBlank()) StudioLabel(issue.text("brief"))
                if (issue.text("reason").isNotBlank()) StudioLabel(issue.text("reason"), color = c.warn)
                data.value.second.forEach { row -> StudioLabel(row.text("body"), color = c.body) }
                Input(comment, "Add a comment", { comment = it }, multiline = true)
                if (state.problem.isNotBlank()) StudioLabel(state.problem, color = c.warn)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(7.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    Action("Comment", comment.isNotBlank() && !state.busy, filled = true) {
                        state.action {
                            state.api.post("/issues/$issueId/comments", fields("body" to comment.trim()))
                            comment = ""
                            state.invalidatePages()
                        }
                    }
                    if (issue.text("status") == "blocked") Action("Retry", !state.busy) {
                        state.action { state.api.post("/issues/$issueId/retry"); state.invalidatePages() }
                    }
                    if (issue.text("status") in listOf("todo", "in_progress", "in_review")) Action("Cancel issue", !state.busy) {
                        state.action { state.api.post("/issues/$issueId/cancel"); state.invalidatePages() }
                    }
                }
            }
        }
    }
}

@Composable
private fun MetricsPage(state: StudioState) {
    val c = StudioTheme.current
    var view by remember { mutableStateOf("Metrics") }
    var runId by remember { mutableStateOf("") }
    val space = state.selectedSpace
    val data = apiData(space, view, state.liveRevision) {
        when (view) {
            "Activity" -> state.api.get("/activity?space_id=${state.api.path(space)}&limit=200").value
            "Runs" -> state.api.get("/runs?space_id=${state.api.path(space)}").value
            else -> coroutineScope {
                val summary = async { state.api.get("/metrics/summary?space_id=${state.api.path(space)}").value }
                val agents = async { state.api.items("/metrics/agents?space_id=${state.api.path(space)}") }
                obj("summary" to summary.await(), "items" to JsonArray(agents.await()))
            }
        }
    }
    LazyColumn(contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(11.dp)) {
        item {
            PageHeading(view)
            Spacer(Modifier.height(8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                listOf("Metrics", "Activity", "Runs").forEach { name -> Action(name, filled = view == name) { view = name } }
            }
            Spacer(Modifier.height(5.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                state.spaces.forEach { row -> Action(row.text("name"), filled = space == row.id()) { state.selectSpace(row.id()) } }
            }
        }
        if (data.value == null) item { DataState(data, "No activity yet.") }
        val rows = data.value?.rows("items").orEmpty()
        if (view == "Metrics") {
            val summary = data.value?.value("summary")
            if (summary != null) item {
                StudioLabel("Last 90 days", 12, c.muted)
                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(18.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Stat("Goals met", summary.text("goals_met"))
                    Stat("Tokens", summary.text("tokens"))
                    Stat("Cost reported", summary.text("cost"))
                    Stat("First token · p95", duration(summary.text("ttft_p95_ms")))
                    Stat("Approval wait · p95", duration(summary.text("waited_p95_ms")))
                }
            }
            items(rows, key = { it.text("agent_id") }) { row ->
                StudioLabel(row.text("name"), 14, bold = true)
                StudioLabel("${row.text("runs")} runs · turn p95 ${duration(row.text("turn_p95_ms")).ifBlank { "—" }}", 12, c.muted)
                Rule()
            }
        } else if (view == "Activity") {
            items(rows.asReversed(), key = { it.text("seq") }) { row ->
                StudioLabel(row.text("action").replace('.', ' ').human(), 14, bold = true)
                StudioLabel("${row.text("actor")} · ${row.text("at")}", 12, c.muted)
                Rule()
            }
        } else {
            items(rows, key = { it.id() }) { row ->
                val agent = state.agents.firstOrNull { it.id() == row.text("agent_id") }?.text("name").orEmpty().ifBlank { "Agent" }
                val status = row.text("state").ifBlank { row.text("stop_reason") }.human()
                TreeItem(Glyph.History, agent, listOf(status, duration(row.text("elapsed_ms"))).filter { it.isNotBlank() }.joinToString(" · ")) {
                    runId = row.id()
                }
            }
        }
        if (rows.isEmpty() && data.value != null && view != "Metrics") item { DataState(data, "No ${view.lowercase()} yet.") }
    }
    if (runId.isNotBlank()) {
        val selected = apiData(runId, state.liveRevision) { state.api.get("/runs/$runId").value }
        StudioModal("Run details", { runId = "" }) {
            val run = selected.value
            if (run == null) DataState(selected, "No run available.")
            else {
                Stat("Engine", run.text("engine"))
                Stat("Stop reason", run.text("stop_reason").human())
                Stat("Elapsed", duration(run.text("elapsed_ms")))
                Stat("Tokens", run.value("usage").text("total_tokens"))
                Stat("Cost reported", run.text("cost"))
                if (run.text("stderr_tail").isNotBlank()) StudioLabel(run.text("stderr_tail"), 11, code = true)
            }
        }
    }
}

@Composable
private fun SettingsPage(state: StudioState) {
    val c = StudioTheme.current
    var engine by remember { mutableStateOf<JsonObject?>(null) }
    val rules = apiData(state.liveRevision) { state.api.items("/permission-rules") }
    LazyColumn(contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item { PageHeading("Settings"); StudioLabel("Engine registry", 16, bold = true) }
        items(state.engines, key = { it.id() }) { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.weight(1f)) {
                    StudioLabel(row.text("name"), 14, bold = true)
                    StudioLabel(row.text("command"), 12, c.muted, code = true)
                }
                if (row.flag("custom")) {
                    Action("Edit", !state.busy) { engine = row }
                    Action("Remove", !state.busy) {
                        state.action { state.api.delete("/engines/${row.id()}"); state.load() }
                    }
                }
            }
            Rule()
        }
        item {
            Action("Register engine", !state.busy, filled = true) { engine = obj() }
            Spacer(Modifier.height(16.dp))
            StudioLabel("Permission rules", 16, bold = true)
        }
        if (rules.value.orEmpty().isEmpty()) item { DataState(rules, "No saved rules.") }
        items(rules.value.orEmpty(), key = { it.id() }) { rule ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.weight(1f)) {
                    StudioLabel(rule.text("pattern"), 12, code = true)
                    val agent = state.agents.firstOrNull { it.id() == rule.text("agent_id") }?.text("name").orEmpty()
                    val space = state.spaces.firstOrNull { it.id() == rule.text("space_id") }?.text("name").orEmpty()
                    StudioLabel(listOf(agent, space, rule.text("engine_id")).filter { it.isNotBlank() }.joinToString(" · "), 11, c.muted)
                }
                Action("Revoke", !state.busy) {
                    state.action { state.api.delete("/permission-rules/${rule.id()}"); state.invalidatePages() }
                }
            }
            Rule()
        }
    }
    engine?.let { editing -> EngineDialog(state, editing, { engine = null }) }
}

@Composable
internal fun EngineDialog(state: StudioState, engine: JsonObject, close: () -> Unit) {
    var name by remember(engine.id()) { mutableStateOf(engine.text("name")) }
    var command by remember(engine.id()) { mutableStateOf(engine.text("command")) }
    var args by remember(engine.id()) { mutableStateOf(engine.list("args").filterIsInstance<JsonPrimitive>().joinToString("\n") { it.content }) }
    var readOnly by remember(engine.id()) { mutableStateOf(engine.value("capabilities").flag("read_only_mode")) }
    StudioModal(if (engine.id().isBlank()) "Register engine" else "Edit engine", close) {
        Input(name, "Name", { name = it })
        Input(command, "Executable on the daemon", { command = it })
        Input(args, "Arguments, one per line", { args = it }, multiline = true)
        Action(if (readOnly) "Read-only mode supported" else "Read-only mode unavailable", filled = readOnly) { readOnly = !readOnly }
        if (state.problem.isNotBlank()) StudioLabel(state.problem, color = StudioTheme.current.warn)
        Action("Save engine", name.isNotBlank() && command.isNotBlank() && !state.busy, filled = true) {
            state.action {
                val input = obj("name" to JsonPrimitive(name.trim()), "command" to JsonPrimitive(command.trim()),
                    "args" to JsonArray(args.lines().filter { it.isNotBlank() }.map(::JsonPrimitive)), "read_only" to JsonPrimitive(readOnly))
                if (engine.id().isBlank()) state.api.post("/engines", input)
                else state.api.patch("/engines/${engine.id()}", input)
                state.load()
                close()
            }
        }
    }
}

@Composable
internal fun GoalDiagnostics(state: StudioState, id: String) {
    val c = StudioTheme.current
    val data = apiData(id, state.liveRevision) {
        coroutineScope {
            val cost = async { state.api.get("/goals/$id/cost").value }
            val timeline = async { state.api.get("/goals/$id/timeline").value.rows("spans") }
            cost.await() to timeline.await()
        }
    }
    val pair = data.value
    if (pair == null) {
        DataState(data, "No timing data.")
        return
    }
    val cost = pair.first
    val split = cost.value("split")
    FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Stat("Elapsed", duration(cost.text("wall_ms")))
        Stat("Tokens", cost.text("tokens"))
        Stat("Cost reported", cost.text("cost"))
        Stat("Approval wait", duration(split.text("waiting_on_you_ms")))
        Stat("Tools and checks", duration(split.text("tools_ms")))
    }
    val people = state.agents.associate { it.id() to it.text("name") }
    cost.rows("by_agent").forEach { row ->
        val name = people[row.text("agent_id")] ?: row.text("engine_id")
        StudioLabel("$name · ${duration(row.text("turn_ms")).ifBlank { "—" }} turn · ${row.text("tokens").ifBlank { "—" }} tokens", 12, c.body)
    }
    if (pair.second.isNotEmpty()) {
        StudioLabel("Timeline", 13, c.muted, bold = true)
        pair.second.takeLast(12).forEach { span ->
            StudioLabel("${span.text("name").human()} · ${duration(span.text("duration_ms"))}", 12, c.body)
        }
    }
}

@Composable
private fun Stat(label: String, value: String) {
    Column(Modifier.widthIn(min = 125.dp)) {
        StudioLabel(label, 11, StudioTheme.current.muted)
        StudioLabel(value.ifBlank { "—" }, 16, bold = true)
    }
}

private fun duration(raw: String): String {
    val ms = raw.toDoubleOrNull()?.toLong() ?: return ""
    return when {
        ms >= 60_000 -> "${ms / 60_000}m ${ms % 60_000 / 1000}s"
        ms >= 1000 -> "${ms / 1000}.${ms % 1000 / 100}s"
        else -> "${ms}ms"
    }
}
