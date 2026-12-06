package legos.studio

import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import java.awt.FileDialog
import java.awt.Frame
import java.net.URI
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.nio.file.attribute.PosixFilePermissions

fun main(args: Array<String>) {
    val transport = DesktopTransport()
    if (args.firstOrNull() == "--snapshot") {
        require(args.size in 2..4) { "Usage: --snapshot output.png [width] [height]" }
        renderPairing(transport, Path.of(args[1]), args.getOrNull(2)?.toInt() ?: 1024, args.getOrNull(3)?.toInt() ?: 700)
        return
    }
    require(args.isEmpty()) { "Usage: [--snapshot output.png [width] [height]]" }
    System.setProperty("apple.awt.fileDialogForDirectories", "true")
    val store = DesktopConnectionStore()
    application {
        Window(
            onCloseRequest = ::exitApplication,
            title = "Legos Studio",
            state = rememberWindowState(width = 1440.dp, height = 900.dp),
        ) {
            Studio(
                transport, store.read(), store::save, "macos",
                pickRepository = { path -> chooseRepository(window, path) },
                canPickRepository = { address -> runCatching { URI(address).host }.getOrNull() in setOf("127.0.0.1", "localhost", "[::1]") },
            )
        }
    }
}

private fun chooseRepository(parent: Frame, path: String): String? {
    val picker = FileDialog(parent, "Choose a Git repository", FileDialog.LOAD)
    try {
        picker.directory = runCatching { Path.of(path).takeIf { Files.isDirectory(it) }?.toString() }
            .getOrNull() ?: System.getProperty("user.home")
        picker.isVisible = true
        return picker.files.firstOrNull()?.absolutePath
    } finally {
        picker.dispose()
    }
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
