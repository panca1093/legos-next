package legos.studio

import kotlinx.coroutines.flow.Flow
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull

internal interface DaemonTransport {
    suspend fun request(node: String, token: String, path: String, body: JsonObject?, key: String, method: String = if (body == null) "GET" else "POST"): DaemonReply
    fun events(connection: NodeConnection, topics: List<String>, after: Long): Flow<JsonObject>
    fun encode(value: String): String
    fun requestId(): String
}

internal data class NodeConnection(val address: String, val token: String)
internal data class DaemonReply(val value: JsonObject, val eventSeq: Long = 0, val etag: String = "")
internal class DaemonFailure(val status: Int, message: String) : Exception(message)

internal class Daemon(private val transport: DaemonTransport, val connection: NodeConnection) {
    suspend fun get(path: String) = transport.request(connection.address, connection.token, path, null, "")
    suspend fun post(path: String, body: JsonObject = obj(), key: String = "") =
        transport.request(connection.address, connection.token, path, body, key)

    suspend fun patch(path: String, body: JsonObject, etag: String = "") =
        transport.request(connection.address, connection.token, path, body, etag, "PATCH")
    suspend fun delete(path: String) =
        transport.request(connection.address, connection.token, path, null, "", "DELETE")

    suspend fun items(path: String) = get(path).value.rows("items")
    fun path(value: String) = transport.encode(value)
    fun requestId() = transport.requestId()
    fun events(topics: List<String>, after: Long) = transport.events(connection, topics, after)
}

internal fun obj(vararg fields: Pair<String, JsonElement>) = JsonObject(mapOf(*fields))
internal fun fields(vararg fields: Pair<String, String>) = obj(*fields.map { it.first to JsonPrimitive(it.second) }.toTypedArray())
internal fun JsonObject.text(key: String) = (get(key) as? JsonPrimitive)?.contentOrNull.orEmpty()
internal fun JsonObject.value(key: String) = get(key) as? JsonObject ?: obj()
internal fun JsonObject.flag(key: String) = (get(key) as? JsonPrimitive)?.booleanOrNull == true
internal fun JsonObject.list(key: String) = (get(key) as? JsonArray).orEmpty()
internal fun JsonObject.rows(key: String) = list(key).filterIsInstance<JsonObject>()
internal fun JsonObject.id() = text("id")
internal fun parseObject(text: String) = Json.parseToJsonElement(text) as JsonObject

internal data class StudioTab(
    val id: String,
    val title: String,
    val kind: TabKind,
    val space: String = "",
    val tree: String = "",
    val path: String = "",
    val line: Int? = null,
    val lead: String = "",
    val parentSession: String = "",
) {
    val topic get() = if (kind == TabKind.Agent) "agent:$id" else "session:$id"
    val endpoint get() = if (kind == TabKind.Agent) "/agents/$id/chat/messages" else "/sessions/$id/messages"
    val modelEndpoint get() = endpoint.removeSuffix("/messages") + "/model"
}

internal enum class TabKind {
    Agent, Session, File, Diff;
    val isChat get() = this == Agent || this == Session
}

internal fun JsonObject.sessionTab() = StudioTab(id(), text("title"), TabKind.Session, text("space_id"), text("worktree_id"), lead = text("lead_agent_id"))
internal fun JsonObject.agentTab() = StudioTab(id(), text("name"), TabKind.Agent)
internal fun isCompact(width: Int) = width < 1000

internal data class ComposerDraft(val text: String, val requestKey: String? = null, val requestBody: String? = null,
    val attachments: List<JsonObject> = emptyList())
internal fun Map<String, ComposerDraft>.editDraft(sessionId: String, text: String) =
    this + (sessionId to ComposerDraft(text, attachments = get(sessionId)?.attachments.orEmpty()))
