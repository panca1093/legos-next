package legos.studio

import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import java.awt.FileDialog
import java.awt.Frame
import java.net.URI
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.nio.file.attribute.PosixFilePermissions
import java.util.Base64

fun main(args: Array<String>) {
    val transport = DesktopTransport()
    if (args.firstOrNull() == "--snapshot") {
        require(args.size in 2..4) { "Usage: --snapshot output.png [width] [height]" }
        renderPairing(transport, Path.of(args[1]), args.getOrNull(2)?.toInt() ?: 1024, args.getOrNull(3)?.toInt() ?: 700)
        return
    }
    require(args.isEmpty()) { "Usage: [--snapshot output.png [width] [height]]" }
    val store = DesktopConnectionStore()
    application {
        Window(
            onCloseRequest = ::exitApplication,
            title = "Legos Studio",
            state = rememberWindowState(width = 1440.dp, height = 900.dp),
        ) {
            CompositionLocalProvider(MermaidRenderer provides ::renderDesktopMermaid) { Studio(
                transport, store.read(), store::save, "macos",
                pickRepository = { path -> choosePath(window, "Choose a Git repository", true, path)?.toString() },
                canPickRepository = { address -> runCatching { URI(address).host }.getOrNull() in setOf("127.0.0.1", "localhost", "[::1]") },
                pickAttachment = { folder ->
                    choosePath(window, if (folder) "Attach a folder" else "Attach a file", folder)?.let {
                        withContext(Dispatchers.IO) { readAttachment(it, folder) }
                    }
                },
            ) }
        }
    }
}

private fun choosePath(parent: Frame, title: String, directory: Boolean, initial: String = ""): Path? {
    val setting = "apple.awt.fileDialogForDirectories"
    val previous = System.setProperty(setting, directory.toString())
    val picker = FileDialog(parent, title, FileDialog.LOAD)
    try {
        picker.directory = runCatching { Path.of(initial).takeIf { initial.isNotBlank() && Files.isDirectory(it) }?.toString() }
            .getOrNull() ?: System.getProperty("user.home")
        picker.isVisible = true
        return picker.files.firstOrNull()?.toPath()
    } finally {
        picker.dispose()
        if (previous == null) System.clearProperty(setting) else System.setProperty(setting, previous)
    }
}

private fun readAttachment(path: Path, folder: Boolean): JsonObject {
    val selected = path.toRealPath()
    val name = path.fileName?.toString() ?: error("Choose a file or a named folder")
    val limit = 8 * 1024 * 1024
    var size = 0
    val files = mutableListOf<JsonObject>()
    fun add(file: Path, relative: String) {
        require(files.size < 128) { "A folder attachment can have up to 128 files" }
        val remaining = limit - size
        val data = Files.newInputStream(file, LinkOption.NOFOLLOW_LINKS).use { it.readNBytes(remaining + 1) }
        require(data.size <= remaining) { "Attachments are limited to 8 MiB per message" }
        size += data.size
        files += fields("path" to relative, "data" to Base64.getEncoder().encodeToString(data))
    }
    if (folder) {
        Files.walk(selected).use { entries ->
            entries.filter { Files.isRegularFile(it, LinkOption.NOFOLLOW_LINKS) }.forEach {
                add(it, selected.relativize(it).joinToString("/"))
            }
        }
        require(files.isNotEmpty()) { "Choose a folder containing at least one file" }
    } else {
        require(Files.isRegularFile(selected, LinkOption.NOFOLLOW_LINKS)) { "Choose a regular file" }
        add(selected, name)
    }
    return obj("name" to JsonPrimitive(name), "kind" to JsonPrimitive(if (folder) "folder" else "file"),
        "size" to JsonPrimitive(size), "files" to JsonArray(files))
}

@OptIn(ExperimentalComposeUiApi::class)
private fun renderPairing(transport: DesktopTransport, output: Path, width: Int, height: Int) {
    val scene = ImageComposeScene(width = width, height = height) { Studio(transport, null, {}, "macos") }
    try {
        scene.render().use { image ->
            checkNotNull(image.encodeToData()).use { Files.write(output, it.bytes) }
        }
    } finally {
        scene.close()
    }
}

private class DesktopConnectionStore {
    private val directory = System.getenv("XDG_CONFIG_HOME")?.takeIf { it.isNotBlank() }?.let(Path::of)
        ?.resolve("legos") ?: Path.of(System.getProperty("user.home"), "Library", "Application Support", "Legos")
    private val record = directory.resolve("device.json")

    fun read(): NodeConnection? = runCatching {
        val saved = parseObject(Files.readString(record))
        NodeConnection(saved.text("address"), saved.text("token")).takeIf { it.address.isNotBlank() && it.token.isNotBlank() }
    }.getOrNull()

    fun save(connection: NodeConnection?) {
        if (connection == null) {
            Files.deleteIfExists(record)
            return
        }
        Files.createDirectories(directory, PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString("rwx------")))
        val temporary = Files.createTempFile(directory, "device-", ".tmp",
            PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString("rw-------")))
        try {
            Files.writeString(temporary, fields("address" to connection.address, "token" to connection.token).toString())
            Files.move(temporary, record, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
        } finally {
            Files.deleteIfExists(temporary)
        }
    }
}
