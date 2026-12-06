package legos.studio

import androidx.compose.ui.graphics.toAwtImage
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.DesktopComposeUiTest
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.runDesktopComposeUiTest
import java.io.File
import javax.imageio.ImageIO
import kotlin.test.Test
import kotlin.time.Duration.Companion.minutes

// Walks every screen against a real daemon. Run with LEGOS_E2E_ADDRESS, LEGOS_E2E_CODE, LEGOS_E2E_REPO and LEGOS_E2E_SHOTS set.
@OptIn(ExperimentalTestApi::class)
class LiveFlowTest {
    private val address = System.getenv("LEGOS_E2E_ADDRESS").orEmpty()
    private val shots = File(System.getenv("LEGOS_E2E_SHOTS") ?: "build/e2e")

    @Test
    fun walksEveryScreenAgainstARealDaemon() {
        if (address.isBlank()) return
        shots.mkdirs()
        runDesktopComposeUiTest(1440, 900, testTimeout = 30.minutes) {
            setContent { Studio(DesktopTransport(), null, {}, "macos") }
            shot("00-pair")
            onNodeWithContentDescription("Daemon address").performTextReplacement(address)
            onNodeWithContentDescription("Pairing code").performTextInput(System.getenv("LEGOS_E2E_CODE"))
            onNodeWithText("Pair device").performClick()
            await("Create your first space")
            shot("01-first-space")
            onNodeWithContentDescription("Space name").performTextInput("Demo")
            onNodeWithContentDescription("Repository path (optional)").performTextInput(System.getenv("LEGOS_E2E_REPO"))
            onNodeWithText("Continue").performClick()
            await("Name your first agent")
            onNodeWithContentDescription("Agent name").performTextInput("Rhea")
            onNodeWithText("Choose engine").performClick()
            await("Test the engine")
            shot("02-engine")
            onNodeWithText("Test & open chat").performClick()
            await("Ask Rhea directly…", 120_000, description = true)
            shot("03-direct-chat")

            for (theme in listOf("light", "dark")) {
                if (theme == "dark") onNodeWithContentDescription("Dark theme").performClick()
                onNodeWithContentDescription("Home").performClick()
                await("Workspace")
                shot("$theme-10-home")
                onNodeWithContentDescription("Sessions").performClick()
                await("Spaces and agents", description = true)
                for (page in listOf("Explorer", "Goal", "Memory", "History")) {
                    onAllNodesWithContentDescription(page)[0].performClick()
                    waitForIdle()
                    shot("$theme-11-inspector-${page.lowercase()}")
                }
                onNodeWithContentDescription("New agent tab").performClick()
                await("Open a conversation")
                shot("$theme-12-new-tab-popover")
                onNodeWithContentDescription("New agent tab").performClick()
                onNodeWithContentDescription("Agents").performClick()
                await("Add agent")
                shot("$theme-20-agents")
                onNodeWithText("Add agent").performClick()
                await("Save agent")
                shot("$theme-21-add-agent")
                onNodeWithContentDescription("Close").performClick()
                onAllNodesWithText("Stats")[0].performClick()
                waitForIdle()
                shot("$theme-22-agent-stats")
                onNodeWithContentDescription("Close").performClick()
                onNodeWithContentDescription("Metrics").performClick()
                await("Issue board")
                shot("$theme-30-metrics")
                onNodeWithText("Issue board").performClick()
                await("Issue board")
                shot("$theme-31-issues")
                onNodeWithContentDescription("Settings").performClick()
                await("Engine registry")
                shot("$theme-40-settings")
                onNodeWithContentDescription("Connection menu").performClick()
                await("Connected to Legos")
                shot("$theme-41-connection-menu")
                onAllNodesWithText("Settings")[0].performClick()
                onNodeWithContentDescription("Search").performClick()
                await("Search sessions or agents", description = true)
                shot("$theme-42-search")
                onNodeWithContentDescription("Close").performClick()
            }

            onNodeWithContentDescription("Sessions").performClick()
            onAllNodesWithContentDescription("New session")[0].performClick()
            await("Start session")
            shot("50-new-session")
            onAllNodesWithText("demo-repo")[1].performClick()
            onNodeWithContentDescription("Session title (optional)").performTextInput("Add a version flag")
            onNodeWithContentDescription("Describe a goal, bug, or question…")
                .performTextInput("Propose a goal: add a --version flag to main.go that prints 0.1.0. Do not start it yet.")
            onNodeWithText("Start session").performClick()
            await("Ask anything, @ to mention agents…", description = true)
            shot("51-session-sent")
            waitUntil(timeoutMillis = 300_000) { onAllNodesWithText("Proposed goal", substring = true).fetchSemanticsNodes().isNotEmpty() ||
                onAllNodesWithText("Start goal").fetchSemanticsNodes().isNotEmpty() }
            shot("52-goal-proposal")
            onNodeWithText("Start goal").performClick()
            var approvals = 0
            waitUntil(timeoutMillis = 900_000) {
                check(onAllNodesWithText("Blocked", substring = true).fetchSemanticsNodes().isEmpty()) { "goal blocked" }
                val always = onAllNodesWithText("Always allow this command").fetchSemanticsNodes()
                if (always.isNotEmpty()) {
                    if (approvals++ == 0) shot("53-permission")
                    onAllNodesWithText("Always allow this command")[0].performClick()
                }
                onAllNodesWithText("Squash merge").fetchSemanticsNodes().isNotEmpty() ||
                    onAllNodesWithText("Accept result").fetchSemanticsNodes().isNotEmpty()
            }
            shot("54-goal-met")
            onNodeWithText(if (onAllNodesWithText("Squash merge").fetchSemanticsNodes().isNotEmpty()) "Squash merge" else "Accept result").performClick()
            waitUntil(timeoutMillis = 60_000) { onAllNodesWithText("Squash merge").fetchSemanticsNodes().isEmpty() &&
                onAllNodesWithText("Accept result").fetchSemanticsNodes().isEmpty() }
            shot("55-merged")
            onNodeWithContentDescription("Settings").performClick()
            await("Engine registry")
            shot("56-settings-rules")
            onAllNodesWithText("Revoke").fetchSemanticsNodes().forEach { _ -> onAllNodesWithText("Revoke")[0].performClick(); await("Engine registry") }
            waitUntil(timeoutMillis = 10_000) { onAllNodesWithText("Revoke").fetchSemanticsNodes().isEmpty() }
            shot("57-settings-revoked")
        }
    }

    private fun ComposeUiTest.await(text: String, timeout: Long = 30_000, description: Boolean = false) = waitUntil(timeoutMillis = timeout) {
        (if (description) onAllNodesWithContentDescription(text) else onAllNodesWithText(text)).fetchSemanticsNodes().isNotEmpty()
    }

    private fun DesktopComposeUiTest.shot(name: String) {
        waitForIdle()
        ImageIO.write(captureToImage().toAwtImage(), "png", File(shots, "$name.png"))
    }
}
