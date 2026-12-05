package legos.studio

import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import java.net.URI
import java.net.URLEncoder
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse
import java.net.http.WebSocket
import java.time.Duration
import java.util.UUID
import java.util.concurrent.CompletionException
import java.util.concurrent.CompletionStage
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

internal class DesktopTransport : DaemonTransport {
    private val http = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(10)).build()

    override suspend fun request(node: String, token: String, path: String, body: kotlinx.serialization.json.JsonObject?, key: String, method: String): DaemonReply {
        val request = HttpRequest.newBuilder(endpoint(node, path))
            .timeout(Duration.ofSeconds(30))
            .header("Accept", "application/json")
        if (token.isNotBlank()) request.header("Authorization", "Bearer $token")
        if (key.isNotBlank()) request.header(if (method == "PATCH") "If-Match" else "Idempotency-Key", key)
        if (body != null) request.header("Content-Type", "application/json")
        request.method(method, if (body == null) HttpRequest.BodyPublishers.noBody() else HttpRequest.BodyPublishers.ofString(body.toString()))
        val result = suspendCancellableCoroutine { waiting ->
            val call = http.sendAsync(request.build(), HttpResponse.BodyHandlers.ofString())
            waiting.invokeOnCancellation { call.cancel(true) }
            call.whenComplete { response, error ->
                if (error != null) waiting.resumeWithException((error as? CompletionException)?.cause ?: error)
                else waiting.resume(response)
            }
        }
        val payload = runCatching { parseObject(result.body()) }.getOrDefault(obj())
        if (result.statusCode() !in 200..299) {
            throw DaemonFailure(result.statusCode(), payload.text("detail").ifBlank { "Daemon returned HTTP ${result.statusCode()}" })
        }
        return DaemonReply(
            payload,
            result.headers().firstValue("X-Event-Seq").orElse("0").toLongOrNull() ?: 0,
            result.headers().firstValue("ETag").orElse(""),
        )
    }

    override fun events(connection: NodeConnection, topics: List<String>, after: Long) = callbackFlow {
        val url = endpoint(connection.address, "/stream")
        val uri = URI(if (url.scheme == "https") "wss" else "ws", url.authority, url.path, null, null)
        val frames = listOf(
            obj("op" to JsonPrimitive("hello"), "client" to fields("platform" to "macos", "version" to "0.1.0")),
            obj("op" to JsonPrimitive("subscribe"), "topics" to JsonArray(topics.map(::JsonPrimitive))),
            obj("op" to JsonPrimitive("resume"), "after" to JsonPrimitive(after)),
        )
        val socket = http.newWebSocketBuilder().connectTimeout(Duration.ofSeconds(10))
            .header("Authorization", "Bearer ${connection.token}")
            .buildAsync(uri, object : WebSocket.Listener {
                private val incoming = StringBuilder()

                override fun onOpen(webSocket: WebSocket) {
                    webSocket.request(1)
                    frames.fold(java.util.concurrent.CompletableFuture.completedFuture(webSocket)) { pending, frame ->
                        pending.thenCompose { it.sendText(frame.toString(), true) }
                    }.exceptionally { failure ->
                        close(failure)
                        webSocket.abort()
                        webSocket
                    }
                }

                override fun onText(webSocket: WebSocket, data: CharSequence, last: Boolean): CompletionStage<*>? {
                    incoming.append(data)
                    if (last) {
                        val frame = runCatching { parseObject(incoming.toString()) }
                        incoming.clear()
                        if (frame.isFailure || trySend(frame.getOrThrow()).isFailure) {
                            close(frame.exceptionOrNull())
                            webSocket.abort()
                            return null
                        }
                    }
                    webSocket.request(1)
                    return null
                }

                override fun onClose(webSocket: WebSocket, statusCode: Int, reason: String): CompletionStage<*>? {
                    close(if (statusCode == 4003) DaemonFailure(401, "Pair this device again") else null)
                    return null
                }

                override fun onError(webSocket: WebSocket, error: Throwable) {
                    close(error)
                }
            })
        socket.whenComplete { _, error -> if (error != null) close(error) }
        awaitClose {
            if (socket.isDone && !socket.isCompletedExceptionally && !socket.isCancelled) socket.getNow(null)?.abort()
            else socket.cancel(true)
        }
    }

    override fun encode(value: String): String = URLEncoder.encode(value, Charsets.UTF_8)
    override fun requestId(): String = UUID.randomUUID().toString()

    private fun endpoint(node: String, path: String): URI {
        val base = runCatching { URI(node.trim().trimEnd('/')) }.getOrNull()
        require(base != null && base.host != null && base.rawUserInfo == null && base.rawPath.orEmpty().isEmpty() &&
            base.rawQuery == null && base.rawFragment == null && base.scheme in listOf("http", "https")) {
            "Use a daemon address such as http://127.0.0.1:7420"
        }
        require(base.scheme == "https" || base.host in setOf("127.0.0.1", "localhost", "[::1]")) {
            "Use HTTPS or connect through a local tunnel for remote daemons"
        }
        return URI("${base.toASCIIString()}/api/v1$path")
    }
}
