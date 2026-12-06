package legos.studio

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.runComposeUiTest
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.flowOf
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertTrue

@OptIn(ExperimentalTestApi::class)
class WorkbenchTest {
    @Test
    fun chatStaysVisibleAndDraftsStayInTheirSessionsAtPhoneWidth() {
        runComposeUiTest {
            setContent {
                Box(Modifier.size(width = 390.dp, height = 720.dp)) {
                    Studio(FixtureTransport(), NodeConnection("http://localhost", "fixture"), {}, "macos")
                }
            }
            onNodeWithContentDescription("Sessions").performClick()
            val spaces = onNodeWithContentDescription("Spaces and agents")
            spaces.performClick()
            onNodeWithText("Research brief").performClick()
            val composer = onNodeWithContentDescription("Ask anything, @ to mention agents…")
            composer.assertIsDisplayed()
            assertTrue(composer.fetchSemanticsNode().size.width > 200)
            composer.performTextInput("Unsent research draft")

            spaces.performClick()
            onNodeWithText("Project session").performClick()
            composer.assertIsDisplayed()
            onNodeWithText("Unsent research draft").assertDoesNotExist()

            onNodeWithText("Research brief").performClick()
            onNodeWithText("Unsent research draft").assertIsDisplayed()
        }
    }

    @Test
    fun typingSpinnerDoesNotOutliveItsSubscription() {
        val typingOn = obj("op" to JsonPrimitive("event"), "type" to JsonPrimitive("session.typing"),
            "topic" to JsonPrimitive("session:ses_research"), "data" to obj("on" to JsonPrimitive(true)))
        runComposeUiTest {
            setContent {
                Box(Modifier.size(width = 390.dp, height = 720.dp)) {
                    Studio(FixtureTransport(extraEvents = listOf(typingOn)), NodeConnection("http://localhost", "fixture"), {}, "macos")
                }
            }
            onNodeWithContentDescription("Sessions").performClick()
            val spaces = onNodeWithContentDescription("Spaces and agents")
            spaces.performClick()
            onNodeWithText("Research brief").performClick()
            waitUntil(timeoutMillis = 5_000) { onAllNodesWithContentDescription("Working").fetchSemanticsNodes().isNotEmpty() }
            spaces.performClick()
            onNodeWithText("Project session").performClick()
            waitUntil(timeoutMillis = 5_000) { onAllNodesWithContentDescription("Working").fetchSemanticsNodes().isEmpty() }
        }
    }

    @Test
    fun attachesRepositoryToAnExistingSpaceAndOffersItInNewSession() {
        val path = "/Users/fixture/Local Repos/payments-api"
        val transport = FixtureTransport()
        runComposeUiTest {
            setContent {
                Studio(transport, NodeConnection("http://localhost", "fixture"), {}, "macos", pickRepository = { path })
            }
            onNodeWithContentDescription("Sessions").performClick()
            onNodeWithContentDescription("Add repository").performClick()
            onNodeWithText("Browse…").performClick()
            onNodeWithText("Connect repository").performClick()
            waitUntil(timeoutMillis = 5_000) {
                onAllNodesWithText("payments-api").fetchSemanticsNodes().isNotEmpty()
            }
            onNodeWithText("payments-api").assertIsDisplayed()
            onAllNodesWithContentDescription("New session")[0].performClick()
            onAllNodesWithText("payments-api")[1].performClick()
            onNodeWithContentDescription("Branch name (optional)").performTextInput("job/local-repo")
            onNodeWithContentDescription("Session title (optional)").performTextInput("Local build")
            onNodeWithContentDescription("Describe a goal, bug, or question…").performTextInput("Inspect the repository")
            onNodeWithText("Start session").performScrollTo().performClick()
            onNodeWithContentDescription("Ask anything, @ to mention agents…").assertIsDisplayed()
        }
        assertTrue(transport.repository.text("id") == "src_fixture")
        assertTrue(transport.repository.text("path") == path)
        assertTrue(transport.session.text("source_id") == "src_fixture")
        assertTrue(transport.session.text("branch") == "job/local-repo")
        assertTrue(transport.firstPrompt == "Inspect the repository")
    }

    @Test
    fun rendersMarkdownAndOpensNestedSourceAndDiffFromTheExplorer() {
        runComposeUiTest {
            setContent {
                Studio(FixtureTransport(withWorktree = true), NodeConnection("http://localhost", "fixture"), {}, "macos")
            }
            onNodeWithContentDescription("Sessions").performClick()
            onNodeWithText("Repository session").performClick()
            onNodeWithText("Architecture").assertIsDisplayed()
            onNodeWithText("Core").assertIsDisplayed()
            onNodeWithText("cmd/server").assertIsDisplayed()
            onNodeWithText("Ran 2 steps").assertIsDisplayed()
            onNodeWithContentDescription("Explorer").performClick()
            onNodeWithText("scripts").performClick()
            onNodeWithText("probe.sh").performClick()
            onNodeWithText("# A shell comment").assertIsDisplayed()
            onNodeWithText("UTF-8 · Read only").assertIsDisplayed()
            onNodeWithText("Unified diff").performClick()
            onNodeWithText("+echo ready").assertIsDisplayed()
            onNodeWithText("Source").performClick()
            onNodeWithText("# A shell comment").assertIsDisplayed()
            onNodeWithText("Back to session thread").performClick()
            onNodeWithText("Architecture").assertIsDisplayed()
        }
    }

    @Test
    fun settingsCollapsesMultilineRulesAndChecksShowTheirCommand() {
        assertTrue(checkLabel(fields("kind" to "command", "state" to "passed").let {
            JsonObject(it + ("spec" to fields("run" to "go vet ./...")))
        }) == "go vet ./...")
        assertTrue(checkLabel(fields("kind" to "http")) == "Http")
        runComposeUiTest {
            setContent {
                Studio(FixtureTransport(), NodeConnection("http://localhost", "fixture"), {}, "macos")
            }
            onNodeWithContentDescription("Settings").performClick()
            onNodeWithText("cat > main.go <<'EOF'").assertIsDisplayed()
            onNodeWithText("+2 lines").assertIsDisplayed()
            onNodeWithText("Rhea · Build studio · Claude Code").assertIsDisplayed()
            onNodeWithText("cat > main.go <<'EOF'").performClick()
            onNodeWithText("+2 lines").assertDoesNotExist()
            onNodeWithText("cat > main.go <<'EOF'\npackage main\nEOF").assertIsDisplayed()
        }
    }

    private class FixtureTransport(private val withWorktree: Boolean = false, private val extraEvents: List<JsonObject> = emptyList()) : DaemonTransport {
        var repository = obj()
            private set
        var session = obj()
            private set
        var firstPrompt = ""
            private set

        override suspend fun request(node: String, token: String, path: String, body: JsonObject?, key: String, method: String): DaemonReply {
            val value = when (path.substringBefore('?')) {
                "/spaces" -> rows(fields("id" to "spc_fixture", "name" to "Build studio"))
                "/engines" -> rows(fields("id" to "eng_claude", "name" to "Claude Code", "command" to "claude-agent-acp", "status" to "ready"))
                "/permission-rules" -> rows(fields("id" to "rul_1", "agent_id" to "agt_fixture", "space_id" to "spc_fixture",
                    "engine_id" to "eng_claude", "pattern" to "cat > main.go <<'EOF'\npackage main\nEOF"))
                "/agents" -> rows(obj("id" to JsonPrimitive("agt_fixture"), "name" to JsonPrimitive("Rhea"), "ready" to JsonPrimitive(true), "can_lead" to JsonPrimitive(true)))
                "/spaces/spc_fixture/sources" -> {
                    check(method == "POST")
                    repository = JsonObject(checkNotNull(body) + ("id" to JsonPrimitive("src_fixture")))
                    repository
                }
                "/spaces/spc_fixture/sessions" -> {
                    check(method == "POST")
                    session = checkNotNull(body)
                    JsonObject(session + ("id" to JsonPrimitive("ses_new")) + ("space_id" to JsonPrimitive("spc_fixture")))
                }
                "/sessions/ses_new/messages" -> {
                    if (method == "POST") firstPrompt = checkNotNull(body).text("text")
                    rows()
                }
                "/worktrees/wt_fixture/files" -> obj("entries" to JsonArray(
                    if (path.endsWith("path=scripts")) listOf(fields("name" to "probe.sh", "kind" to "file"))
                    else listOf(fields("name" to "scripts", "kind" to "dir"), fields("name" to "README.md", "kind" to "file")),
                ))
                "/worktrees/wt_fixture/file" -> fields("language" to "sh", "content" to "# A shell comment\necho ready\n")
                "/worktrees/wt_fixture/diff" -> obj("files" to JsonArray(listOf(fields(
                    "path" to "scripts/probe.sh", "patch" to "@@ -1,1 +1,2 @@\n # A shell comment\n+echo ready\n",
                ))))
                "/sessions/ses_worktree/messages" -> {
                    val author = fields("kind" to "agent", "agent_id" to "agt_fixture")
                    fun message(id: String, part: JsonObject) =
                        obj("id" to JsonPrimitive(id), "author" to author, "parts" to JsonArray(listOf(part)))
                    rows(
                        message("msg_tool_1", fields("type" to "tool", "title" to "Read source", "status" to "completed")),
                        message("msg_tool_2", fields("type" to "tool", "title" to "Read test", "status" to "completed")),
                        message("msg_text", fields("type" to "text", "text" to
                            "### Architecture\n\n| Piece | Path |\n| --- | --- |\n| **Core** | `cmd/server` |")),
                    )
                }
                "/spaces/spc_fixture/tree" -> if (withWorktree) obj("repos" to JsonArray(listOf(obj(
                    "source" to fields("id" to "src_repo", "kind" to "repo", "name" to "Local repo", "base_branch" to "main"),
                    "worktrees" to JsonArray(listOf(obj(
                        "id" to JsonPrimitive("wt_fixture"),
                        "source_id" to JsonPrimitive("src_repo"),
                        "branch" to JsonPrimitive("session/local"),
                        "sessions" to JsonArray(listOf(fields("id" to "ses_worktree", "space_id" to "spc_fixture",
                            "worktree_id" to "wt_fixture", "title" to "Repository session", "lead_agent_id" to "agt_fixture"))),
                    ))),
                )))) else obj("repos" to JsonArray(
                    if (repository.isEmpty()) emptyList() else listOf(obj("source" to repository)),
                ), "loose_sessions" to JsonArray(listOf(
                    fields("id" to "ses_research", "space_id" to "spc_fixture", "title" to "Research brief"),
                    fields("id" to "ses_project", "space_id" to "spc_fixture", "title" to "Project session"),
                )))
                else -> rows()
            }
            return DaemonReply(value)
        }

        override fun events(connection: NodeConnection, topics: List<String>, after: Long) =
            flowOf(fields("op" to "welcome"), *extraEvents.filter { it.text("topic") in topics }.toTypedArray())
        override fun encode(value: String) = value
        override fun requestId() = "fixture-key"
        private fun rows(vararg items: JsonObject) = obj("items" to JsonArray(items.toList()))
    }
}
