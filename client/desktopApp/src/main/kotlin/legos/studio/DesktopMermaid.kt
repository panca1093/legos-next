package legos.studio

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runInterruptible
import org.jetbrains.skia.Image
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.TimeUnit
import kotlin.math.roundToInt

internal suspend fun renderDesktopMermaid(source: String, dark: Boolean): ImageBitmap? = runInterruptible(Dispatchers.IO) {
    if (source.length > 32_000 || source.lineSequence().count() > 350) return@runInterruptible null
    val executable = System.getenv("LEGOS_MERMAID_RENDERER")?.takeIf { it.isNotBlank() } ?: ProcessHandle.current().info().command()
        .orElse(null)?.let { Path.of(it).parent?.parent?.resolve("app/mmdr") }
        ?.takeIf { Files.isExecutable(it) }?.toString() ?: "mmdr"
    val directory = Files.createTempDirectory("legos-mermaid-")
    try {
        val input = Files.writeString(directory.resolve("diagram.mmd"), source)
        val size = directory.resolve("size.json")
        val output = directory.resolve("diagram.png")
        val args = listOf(executable, "-i", input.toString(), "-t", if (dark) "dark" else "default")
        if (!runMermaid(args + "--size", size)) return@runInterruptible null
        val dimensions = parseObject(Files.readString(size))
        val width = dimensions.text("width").toDoubleOrNull() ?: return@runInterruptible null
        val height = dimensions.text("height").toDoubleOrNull() ?: return@runInterruptible null
        if (!width.isFinite() || !height.isFinite() || width <= 0 || height <= 0) return@runInterruptible null
        val scale = minOf(1.0, 1600 / width, 2400 / height)
        val argsForPng = listOf("-e", "png", "-o", output.toString(),
            "-w", (width * scale).roundToInt().coerceAtLeast(1).toString(), "-H", (height * scale).roundToInt().coerceAtLeast(1).toString())
        if (!runMermaid(args + argsForPng) || Files.size(output) !in 1..8_000_000) return@runInterruptible null
        Image.makeFromEncoded(Files.readAllBytes(output)).toComposeImageBitmap()
    } catch (_: IOException) {
        null
    } catch (_: IllegalArgumentException) {
        null
    } finally {
        directory.toFile().deleteRecursively()
    }
}

private fun runMermaid(args: List<String>, stdout: Path? = null): Boolean {
    val process = ProcessBuilder(args)
        .redirectOutput(if (stdout == null) ProcessBuilder.Redirect.DISCARD else ProcessBuilder.Redirect.to(stdout.toFile()))
        .redirectError(ProcessBuilder.Redirect.DISCARD).start()
    try {
        return process.waitFor(4, TimeUnit.SECONDS) && process.exitValue() == 0
    } finally {
        process.destroyForcibly()
    }
}
