package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.serialization.json.JsonObject

@Composable
internal fun WorkspaceHome(
    state: StudioState, openSpace: (String) -> Unit, newSession: () -> Unit, addSpace: () -> Unit, addRepo: () -> Unit,
) {
    val c = StudioTheme.current
    val data = apiData(state.liveRevision) {
        coroutineScope {
            val summary = async { state.api.get("/metrics/summary").value }
            val runs = async { state.api.items("/runs?limit=100") }
            summary.await() to runs.await()
        }
    }
    val runs = data.value?.second.orEmpty()
    val metrics = data.value?.first
    BoxWithConstraints(Modifier.fillMaxSize().background(c.canvas)) {
        val wide = maxWidth >= 1080.dp
        val leftWidth = maxWidth * 0.32f
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 22.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalArrangement = Arrangement.spacedBy(9.dp)) {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    StudioLabel("Workspace", 24, bold = true)
                    StudioLabel(if (state.connected) "Connected to Legos" else "Reconnecting to Legos…", 12, c.body)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Action("Add space", onClick = addSpace)
                    Action("New session", filled = true, darkPrimary = true, onClick = newSession)
                }
            }
            if (wide) {
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    DashboardSpaces(state, metrics, Modifier.width(leftWidth), openSpace, addRepo)
                    DashboardWork(state, data, runs, metrics, Modifier.weight(1f))
                }
            } else {
                DashboardSpaces(state, metrics, Modifier.fillMaxWidth(), openSpace, addRepo)
                DashboardWork(state, data, runs, metrics, Modifier.fillMaxWidth())
            }
        }
    }
}

@Composable
private fun DashboardSpaces(
    state: StudioState, metrics: JsonObject?, modifier: Modifier, openSpace: (String) -> Unit, addRepo: () -> Unit,
) {
    val c = StudioTheme.current
    Column(modifier, verticalArrangement = Arrangement.spacedBy(16.dp)) {
        DashboardSection {
            StudioLabel("Engine usage · last 90 days", 11, c.muted)
            Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                StudioLabel(metrics?.text("tokens")?.ifBlank { "—" } ?: "—", 25, bold = true)
                StudioLabel("tokens", 11, c.muted, modifier = Modifier.padding(bottom = 3.dp))
            }
            val cost = metrics?.text("cost").orEmpty()
            if (cost.isNotEmpty()) StudioLabel("Reported cost · USD $cost", 11, c.body, code = true)
            Spacer(Modifier.height(3.dp))
            Rule()
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                StudioLabel("Spaces · ${state.spaces.size}", 13, bold = true, modifier = Modifier.weight(1f))
                if (state.selectedSpace.isNotEmpty()) Action("Connect repo", onClick = addRepo)
            }
            state.spaces.forEach { space ->
                TreeItem(Glyph.Repo, space.text("name"), selected = state.selectedSpace == space.id()) { openSpace(space.id()) }
            }
        }
        DashboardSection {
            StudioLabel("Agents", 14, bold = true)
            state.agents.forEach { agent ->
                Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    AgentMark(agent)
                    Column(Modifier.weight(1f)) {
                        StudioLabel(agent.text("name"), 12, bold = true)
                        StudioLabel(agent.text("role"), 11, c.muted)
                    }
                    StudioLabel(agent.text("status").human(), 11, if (agent.text("status") == "waiting") c.warn else c.muted)
                }
            }
        }
    }
}

@Composable
private fun DashboardWork(
    state: StudioState, data: ApiData<Pair<JsonObject, List<JsonObject>>>, runs: List<JsonObject>, metrics: JsonObject?, modifier: Modifier,
) {
    val c = StudioTheme.current
    val waiting = state.needs + state.questions
    Column(modifier, verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DashboardTile("Goals met", metrics?.text("goals_met").orEmpty(), Glyph.Goal, Modifier.weight(1f), highlight = true)
            DashboardTile("Needs approval", state.needs.size.toString(), Glyph.Warning, Modifier.weight(1f), warning = true)
            DashboardTile("Agents", state.agents.size.toString(), Glyph.Network, Modifier.weight(1f))
        }
        waiting.forEach { item ->
            Box(Modifier.fillMaxWidth().clip(studioControl).background(c.warnSurface).border(1.dp, c.warnBorder, studioControl)
                .clickable(role = Role.Button) { state.action { state.lookupPermission(item) } }.padding(10.dp)) {
                StudioLabel(item.text("question").ifBlank { item.value("tool_call").text("title") }, 12, c.warn)
            }
        }
        DashboardSection {
            StudioLabel("Agent throughput", 14, bold = true)
            val days = runs.mapNotNull { run -> run.text("created_at").take(10).takeIf { it.length == 10 } }
                .groupingBy { it }.eachCount().toList().sortedBy { it.first }.takeLast(7)
            if (days.isEmpty()) StudioLabel("Run history will appear after your first session.", 12, c.muted)
            else {
                val max = days.maxOf { it.second }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceAround, verticalAlignment = Alignment.Bottom) {
                    days.forEach { (day, count) ->
                        Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(5.dp)) {
                            StudioLabel(count.toString(), 10, c.muted, code = true)
                            Box(Modifier.width(22.dp).height((76f * count / max).dp).background(c.accent, RoundedCornerShape(4.dp)))
                            StudioLabel(day.takeLast(5), 10, c.muted, code = true)
                        }
                    }
                }
            }
        }
        DashboardSection {
            val search = remember { mutableStateOf("") }
            FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                StudioLabel("Recent Agent Activities", 14, bold = true)
                if (runs.isNotEmpty()) Input(search.value, "Search runs…", { search.value = it }, Modifier.width(186.dp))
            }
            if (data.problem.isNotEmpty()) StudioLabel(data.problem, 12, c.warn)
            if (data.value == null && data.problem.isEmpty()) StudioLabel("Loading runs…", 12, c.muted)
            if (data.value != null && runs.isEmpty()) StudioLabel("No recorded runs.", 12, c.muted)
            val agents = state.agents.associateBy { it.id() }
            val spaces = state.spaces.associateBy { it.id() }
            runs.filter { run ->
                val q = search.value.trim()
                listOf(run.id(), agents[run.text("agent_id")]?.text("name"), spaces[run.text("space_id")]?.text("name"),
                    run.text("stop_reason")).filterNotNull().any { it.contains(q, ignoreCase = true) }
            }.take(10).forEach { run ->
                Rule()
                val agent = agents[run.text("agent_id")]
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    AgentMark(agent, 16)
                    Column(Modifier.weight(1f)) {
                        StudioLabel(agent?.text("name") ?: "Agent", 12, bold = true)
                        StudioLabel(spaces[run.text("space_id")]?.text("name").orEmpty(), 11, c.muted)
                    }
                    StudioLabel(run.text("stop_reason").ifBlank { run.text("state") }.human(), 11, c.muted, lines = 1)
                    StudioLabel(run.text("created_at").take(10), 10, c.muted, code = true)
                }
            }
        }
    }
}

@Composable
private fun DashboardTile(label: String, value: String, glyph: Glyph, modifier: Modifier, highlight: Boolean = false, warning: Boolean = false) {
    val c = StudioTheme.current
    val color = if (highlight) Color.White else if (warning) c.warn else c.ink
    Column(modifier.heightIn(min = 94.dp).clip(studioFrame)
        .then(if (highlight) Modifier.background(Brush.linearGradient(listOf(Color(0xff007970), Color(0xff00b5a5))))
            else Modifier.background(if (warning) c.warnSurface else c.surface).border(1.dp, if (warning) c.warnBorder else c.line, studioFrame))
        .padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            StudioLabel(label, 11, if (highlight || warning) color else c.muted, lines = 1, modifier = Modifier.weight(1f))
            LineIcon(glyph, if (highlight || warning) color else c.muted, 13)
        }
        StudioLabel(value.ifBlank { "—" }, 24, color, bold = true)
    }
}

@Composable
private fun DashboardSection(content: @Composable ColumnScope.() -> Unit) {
    val c = StudioTheme.current
    Column(Modifier.fillMaxWidth().background(c.surface, studioFrame).border(1.dp, c.line, studioFrame).padding(15.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
}
