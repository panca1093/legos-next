package legos.studio

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.takeWhile
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

internal data class SpaceTree(val sources: List<JsonObject>, val worktrees: List<JsonObject>, val sessions: List<JsonObject>)
internal data class ThreadUi(val tabId: String = "", val messages: List<JsonObject> = emptyList(), val goals: List<JsonObject> = emptyList())
internal enum class InspectorPage(val label: String) { Explorer("Explorer"), Goal("Goal"), Memory("Memory"), History("History") }

internal class StudioState(
    val api: Daemon,
    private val scope: CoroutineScope,
    private val onRevoked: () -> Unit,
) {
    var busy by mutableStateOf(false)
        private set
    var loaded by mutableStateOf(false)
        private set
    var problem by mutableStateOf("")
    var connected by mutableStateOf(false)
        private set
    var spaces by mutableStateOf(emptyList<JsonObject>())
        private set
    var agents by mutableStateOf(emptyList<JsonObject>())
        private set
    var engines by mutableStateOf(emptyList<JsonObject>())
        private set
    var needs by mutableStateOf(emptyList<JsonObject>())
        private set
    var questions by mutableStateOf(emptyList<JsonObject>())
        private set
    var liveRevision by mutableLongStateOf(0)
        private set
    var permissions by mutableStateOf(emptyMap<String, JsonObject>())
        private set
    var trees by mutableStateOf(emptyMap<String, SpaceTree>())
        private set
    var tabs by mutableStateOf(emptyList<StudioTab>())
        private set
    var active by mutableStateOf<StudioTab?>(null)
        private set
    var selectedSpace by mutableStateOf("")
        private set
    var thread by mutableStateOf(ThreadUi())
        private set
    var drafts by mutableStateOf(emptyMap<String, ComposerDraft>())
        private set
    var originMessage by mutableStateOf("")
        private set
    var typing by mutableStateOf(emptySet<String>())
        private set

    private val history = mutableListOf<StudioTab>()
    private val snapshots = Mutex()
    var historyPosition by mutableStateOf(-1)
        private set
    val canGoBack get() = historyPosition > 0
    val canGoForward get() = historyPosition < history.lastIndex

    fun action(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        problem = ""
        scope.launch {
            try {
                block()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                report(failure)
            } finally {
                busy = false
            }
        }
    }

    fun report(failure: Exception) {
        if (failure is DaemonFailure && failure.status == 401) onRevoked()
        else problem = failure.message ?: "Could not reach the daemon"
    }

    suspend fun load() = coroutineScope {
        val spaceList = async { api.items("/spaces").filter { it.text("archived_at").isEmpty() } }
        val agentList = async { api.items("/agents") }
        val engineList = async { api.items("/engines") }
        val pending = async { api.items("/permissions") }
        val openQuestions = async { api.items("/questions") }
        spaces = spaceList.await()
        agents = agentList.await()
        engines = engineList.await()
        needs = pending.await()
        questions = openQuestions.await()
        if (selectedSpace.isEmpty()) selectedSpace = spaces.firstOrNull()?.id().orEmpty()
        loaded = true
    }

    suspend fun loadTree(space: String) {
        if (space.isEmpty()) return
        val tree = api.get("/spaces/$space/tree").value
        val repos = tree.rows("repos")
        val worktrees = repos.flatMap { it.rows("worktrees") }
        val sessions = worktrees.flatMap { it.rows("sessions") } + tree.rows("loose_sessions")
        val current = sessions.associate { it.id() to it.sessionTab() }
        trees += space to SpaceTree(repos.map { it.value("source") } + tree.rows("other_sources"), worktrees, sessions)
        tabs = tabs.map { current[it.id] ?: it }
        for (index in history.indices) current[history[index].id]?.let { history[index] = it }
        active?.let { current[it.id]?.let { refreshed -> active = refreshed } }
    }

    suspend fun searchHistory(query: String = "", space: String = ""): List<StudioTab> =
        api.items("/history?space_id=${api.path(space)}&q=${api.path(query)}").map { it.sessionTab() }

    suspend fun updateSession(tab: StudioTab, title: String, lead: String) {
        val changed = api.patch("/sessions/${tab.id}", fields("title" to title, "lead_agent_id" to lead)).value.sessionTab()
        tabs = tabs.map { if (it.id == changed.id) changed else it }
        for (index in history.indices) if (history[index].id == changed.id) history[index] = changed
        if (active?.id == tab.id) active = changed
        loadTree(tab.space)
    }

    suspend fun answerQuestion(tab: StudioTab, issue: String, answer: String) {
        if (issue.isNotBlank()) api.post("/issues/$issue/retry", fields("answer" to answer))
        else api.post(tab.endpoint, fields("text" to answer), api.requestId())
        refresh(tab)
    }

    fun tabAgent(tab: StudioTab): JsonObject? = agents.firstOrNull { it.id() == if (tab.kind == TabKind.Agent) tab.id else tab.lead }

    fun invalidatePages() { liveRevision++ }

    fun selectSpace(space: String) {
        selectedSpace = space
    }

    fun open(tab: StudioTab, message: String = "") {
        originMessage = message
        tabs = if (tabs.none { it.id == tab.id }) tabs + tab else tabs.map { if (it.id == tab.id) tab else it }
        if (active != tab) {
            history.subList(historyPosition + 1, history.size).clear()
            history.add(tab)
            historyPosition = history.lastIndex
            activate(tab)
        }
    }

    fun go(offset: Int) {
        val next = historyPosition + offset
        val tab = history.getOrNull(next) ?: return
        historyPosition = next
        if (tabs.none { it.id == tab.id }) tabs += tab
        originMessage = ""
        activate(tab)
    }

    fun close(tab: StudioTab) {
        val index = tabs.indexOf(tab)
        tabs = tabs.filterNot { it.id == tab.id }
        if (active != tab) return
        val previous = tabs.getOrNull((index - 1).coerceAtLeast(0))
        if (previous == null) active = null else open(previous)
    }

    private fun activate(tab: StudioTab) {
        active = tab
        if (tab.space.isNotEmpty()) selectSpace(tab.space)
    }

    private fun currentSession() = active?.let { if (it.kind == TabKind.Session) it.id else it.parentSession }.orEmpty()

    fun file(tree: String, space: String, path: String, line: Int? = null) =
        open(StudioTab("file:$tree:$path", path.substringAfterLast('/'), TabKind.File, space, tree, path, line, parentSession = currentSession()))

    fun diff(tree: String, space: String) =
        open(StudioTab("diff:$tree", "Changes", TabKind.Diff, space, tree, parentSession = currentSession()))

    fun edit(tab: StudioTab, value: String) {
        drafts = drafts.editDraft(tab.id, value)
    }

    fun attachDraft(tab: StudioTab, item: JsonObject) {
        val draft = drafts[tab.id] ?: ComposerDraft("")
        val attachments = draft.attachments + item
        require(attachments.size <= 6) { "Attach up to six files or folders" }
        require(attachments.sumOf { it.text("size").toLongOrNull() ?: 0 } <= 8L * 1024 * 1024) { "Attachments are limited to 8 MiB per message" }
        drafts += tab.id to ComposerDraft(draft.text, attachments = attachments)
    }

    fun removeDraftAttachment(tab: StudioTab, index: Int) {
        val draft = drafts[tab.id] ?: return
        val attachments = draft.attachments.toMutableList().apply { removeAt(index) }
        drafts += tab.id to ComposerDraft(draft.text, attachments = attachments)
    }

    fun send(tab: StudioTab, destination: StudioTab? = null) = action { submitDraft(tab, destination) }

    fun stop(tab: StudioTab) {
        problem = ""
        scope.launch {
            try {
                api.post("/sessions/${tab.id}/stop")
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                report(failure)
            }
        }
    }

    suspend fun submitDraft(tab: StudioTab, destination: StudioTab? = null) {
        val draft = drafts[tab.id] ?: return
        if (draft.text.isBlank() && draft.attachments.isEmpty()) return
        val suffix = destination?.let {
            "\n\nPropose this goal into the selected session chat \"${it.title}\" (space_id=${it.space}, session_id=${it.id})."
        }.orEmpty()
        val text = draft.text.trim() + suffix
        val key = draft.requestKey?.takeIf { draft.requestBody == text } ?: api.requestId()
        val sending = draft.copy(requestKey = key, requestBody = text)
        drafts += tab.id to sending
        val message = if (draft.attachments.isEmpty()) fields("text" to text)
        else obj("text" to JsonPrimitive(text), "attachments" to JsonArray(draft.attachments))
        api.post(tab.endpoint, message, key)
        if (drafts[tab.id] == sending) drafts -= tab.id
        refresh(tab)
    }

    suspend fun refresh(tab: StudioTab?): Long = snapshots.withLock { readSnapshot(tab) }

    private suspend fun readSnapshot(tab: StudioTab?): Long = coroutineScope {
        val openQuestions = async { api.items("/questions") }
        val chat = tab?.takeIf { it.kind.isChat }
        if (chat == null) {
            val pending = api.get("/permissions")
            needs = pending.value.rows("items")
            questions = openQuestions.await()
            return@coroutineScope pending.eventSeq
        }
        val messages = async { api.get(chat.endpoint + "?limit=200&latest=true") }
        val goalList = if (chat.kind == TabKind.Session) async {
            api.items("/spaces/${chat.space}/goals").filter { it.text("session_id") == chat.id }
        } else null
        val reply = messages.await()
        val records = reply.value.rows("items")
        val pending = async { api.items("/permissions") }
        val resolved = async {
            if (records.any { row -> row.rows("parts").any { it.text("card") == "permission" } })
                api.items("/permissions?state=resolved")
            else emptyList()
        }
        val goals = goalList?.await().orEmpty()
        val waiting = pending.await()
        permissions = (resolved.await() + waiting).associateBy { it.id() }
        needs = waiting
        questions = openQuestions.await()
        if (active?.id == tab.id) thread = ThreadUi(chat.id, records, goals)
        reply.eventSeq
    }

    suspend fun follow(tab: StudioTab?, space: String, goalIds: List<String>) {
        var wait = 500L
        val topics = buildList {
            add("needs")
            add("node")
            goalIds.forEach { add("goal:$it") }
            if (tab?.kind?.isChat == true) add(tab.topic)
            if (space.isNotEmpty()) add("space:$space")
        }
        while (currentCoroutineContext().isActive) {
            try {
                typing = typing.filterTo(mutableSetOf()) { "session:$it" in topics }
                val since = refresh(tab)
                if (tab?.kind == TabKind.Session) {
                    val session = api.get("/sessions/${tab.id}").value
                    typing = if (session.flag("busy")) typing + tab.id else typing - tab.id
                    if (session.text("title").isNotEmpty() && session.text("title") != tab.title) loadTree(tab.space)
                }
                api.events(topics, since).buffer(256).takeWhile { it.text("op") != "resync_required" }.collect { event ->
                    if (event.text("op") == "welcome") {
                        connected = true
                        wait = 500L
                    }
                    if (event.text("op") == "event") {
                        val kind = event.text("type")
                        if (kind == "session.typing") {
                            val id = event.text("topic").removePrefix("session:")
                            typing = if (event.value("data").flag("on")) typing + id else typing - id
                        }
                        if (kind in listOf("agent.status", "metrics.tick")) {
                            agents = api.items("/agents")
                        }
                        if (event.text("topic") != "node") refresh(tab)
                        if (kind in listOf("worktree.updated", "session.created", "session.updated") && space.isNotEmpty()) loadTree(space)
                        if (kind.startsWith("issue.") || kind in listOf("agent.status", "metrics.tick", "span.ended")) liveRevision++
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (failure is DaemonFailure && failure.status == 401) {
                    onRevoked()
                    return
                }
            } finally {
                connected = false
            }
            delay(wait)
            wait = (wait * 2).coerceAtMost(10_000)
        }
    }

    suspend fun lookupPermission(approval: JsonObject) {
        val id = approval.text("session_id")
        if (id.startsWith("ses_")) {
            open(api.get("/sessions/$id").value.sessionTab())
            return
        }
        val affected = spaces.firstNotNullOfOrNull { space ->
            api.items("/spaces/${space.id()}/goals").firstOrNull { goal ->
                goal.rows("issues").any { it.id() == id }
            }
        } ?: return
        open(api.get("/sessions/${affected.text("session_id")}").value.sessionTab())
    }

    suspend fun goalAction(tab: StudioTab, goal: String, action: String, payload: JsonObject = obj()) {
        api.post("/goals/$goal/$action", payload)
        refresh(tab)
    }

    suspend fun createSpace(name: String): JsonObject = api.post("/spaces", fields("name" to name)).value

    suspend fun attach(space: String, path: String) {
        api.post("/spaces/$space/sources", fields("kind" to "repo", "name" to path.trimEnd('/').substringAfterLast('/'), "path" to path, "base_branch" to "HEAD"))
    }

    suspend fun addFirstAgent(name: String, engine: String): JsonObject =
        api.post("/agents", obj(
            "name" to JsonPrimitive(name), "role" to JsonPrimitive("Lead"),
            "engine_id" to JsonPrimitive(engine), "can_lead" to JsonPrimitive(true),
        )).value

    suspend fun newSession(space: String, source: String, lead: String, mode: String, branch: String, base: String, worktree: String): StudioTab {
        val result = api.post("/spaces/$space/sessions", fields(
            "mode" to mode, "source_id" to source, "lead_agent_id" to lead, "branch" to branch,
            "from_branch" to base, "worktree_id" to worktree,
        )).value.sessionTab()
        loadTree(space)
        return result
    }
}
