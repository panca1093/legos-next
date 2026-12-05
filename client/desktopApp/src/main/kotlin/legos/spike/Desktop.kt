package legos.spike

import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import java.io.File

fun main(args: Array<String>) {
    if (args.size == 2 && args[0] == "--snapshot") {
        renderSnapshot(File(args[1]))
        return
    }
    require(args.isEmpty()) { "Usage: [--snapshot output.png]" }
    application {
        Window(
            onCloseRequest = ::exitApplication,
            title = "Legos",
            state = rememberWindowState(width = 920.dp, height = 620.dp),
        ) {
            Workspace()
        }
    }
}

@OptIn(ExperimentalComposeUiApi::class)
private fun renderSnapshot(file: File) {
    val scene = ImageComposeScene(width = 920, height = 620) { Workspace() }
    try {
        scene.render().use { image ->
            checkNotNull(image.encodeToData()).use { data ->
                file.writeBytes(data.bytes)
            }
        }
    } finally {
        scene.close()
    }
}
