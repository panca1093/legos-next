package legos.studio

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performMouseInput
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.runComposeUiTest
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.flow
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertTrue

@OptIn(ExperimentalTestApi::class)
class WorkbenchTest {
    @Test
    fun chatStaysVisibleAndDraftsStayInTheirSessionsAtPhoneWidth() {
        runDesktopComposeUiTest(390, 720) {
            setContent {
                Box(Modifier.size(width = 390.dp, height = 720.dp)) {
                    Studio(FixtureTransport(), NodeConnection("http://localhost", "fixture"), {}, "macos", pickAttachment = { null })
                }
            }
            onNodeWithContentDescription("Sessions").performClick()
            val spaces = onNodeWithContentDescription("Spaces and agents")
            spaces.performClick()
            onNodeWithText("Research brief").performClick()
            val composer = onNodeWithContentDescription("Ask anything, @ to mention agents…")
            composer.assertIsDisplayed()
            assertTrue(composer.fetchSemanticsNode().size.width > 200)
            val compactHeight = composer.fetchSemanticsNode().size.height
            assertTrue(compactHeight in 40..80)
            onNodeWithText("Attach").assertIsDisplayed()
            composer.performTextInput("Unsent research draft")

            spaces.performClick()
            onNodeWithText("Project session").performClick()
            composer.assertIsDisplayed()
            onNodeWithText("Unsent research draft").assertDoesNotExist()

            onNodeWithText("Research brief").performClick()
            onNodeWithText("Unsent research draft").assertIsDisplayed()
            composer.performTextInput("\nAnother line\nOne more line")
            assertTrue(composer.fetchSemanticsNode().size.height > compactHeight)
        }
    }

    @Test
    fun runningSessionCanBeStoppedAfterSwitchingTabs() {
        val transport = FixtureTransport(researchRunning = true)
        runComposeUiTest {
            setContent {
                Box(Modifier.size(width = 390.dp, height = 720.dp)) {
                    Studio(transport, NodeConnection("http://localhost", "fixture"), {}, "macos")
                }
            }
            onNodeWithContentDescription("Sessions").performClick()
            val spaces = onNodeWithContentDescription("Spaces and agents")
            spaces.performClick()
            onNodeWithText("Research brief").performClick()
            waitUntil(timeoutMillis = 5_000) { onAllNodesWithContentDescription("Working").fetchSemanticsNodes().isNotEmpty() }
            onNodeWithContentDescription("Stop turn").assertIsDisplayed()
            onNodeWithContentDescription("Send message").assertDoesNotExist()
            spaces.performClick()
            onNodeWithText("Project session").performClick()
            waitUntil(timeoutMillis = 5_000) { onAllNodesWithContentDescription("Working").fetchSemanticsNodes().isEmpty() }
            onNodeWithContentDescription("Send message").assertIsDisplayed()
            onNodeWithContentDescription("Stop turn").assertDoesNotExist()

            onNodeWithText("Research brief").performClick()
            waitUntil(timeoutMillis = 5_000) { onAllNodesWithContentDescription("Working").fetchSemanticsNodes().isNotEmpty() }
            onNodeWithContentDescription("Stop turn").performClick()
            waitUntil(timeoutMillis = 5_000) { onAllNodesWithContentDescription("Working").fetchSemanticsNodes().isEmpty() }
            onNodeWithContentDescription("Send message").assertIsDisplayed()
            onNodeWithContentDescription("Stop turn").assertDoesNotExist()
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
            onNodeWithContentDescription("Base branch").performClick()
            onNodeWithContentDescription("Select branch main").performClick()
            onNodeWithContentDescription("New branch name (optional)").performTextInput("job/local-repo")
            onNodeWithContentDescription("Session title (optional)").assertDoesNotExist()
            onNodeWithContentDescription("Describe a goal, bug, or question…").performTextInput("Inspect the repository")
            onNodeWithText("Start session").performScrollTo().performClick()
            onNodeWithContentDescription("Ask anything, @ to mention agents…").assertIsDisplayed()
        }
        assertTrue(transport.repository.text("id") == "src_fixture")
        assertTrue(transport.repository.text("path") == path)
        assertTrue(transport.session.text("source_id") == "src_fixture")
        assertTrue(transport.session.text("branch") == "job/local-repo")
        assertTrue(transport.session.text("from_branch") == "main")
        assertTrue("title" !in transport.session)
        assertTrue(transport.firstPrompt == "Inspect the repository")
    }

    @Test
    fun startsAnotherSessionOnAnExistingWorktree() {
        val transport = FixtureTransport(withWorktree = true)
        runComposeUiTest {
            setContent { Studio(transport, NodeConnection("http://localhost", "fixture"), {}, "macos") }
            onNodeWithContentDescription("Sessions").performClick()
            onAllNodesWithContentDescription("New session")[0].performClick()
            onAllNodesWithText("Local repo")[1].performClick()
            onNodeWithText("Reuse worktree").performClick()
            onNodeWithText("Choose a branch").performClick()
            onNodeWithContentDescription("Select branch session/local").performClick()
            onNodeWithText("Start session").performScrollTo().performClick()
            onNodeWithContentDescription("Ask anything, @ to mention agents…").assertIsDisplayed()
        }
        assertTrue(transport.session.text("mode") == "reuse")
        assertTrue(transport.session.text("worktree_id") == "wt_fixture")
    }

    @Test
    fun activeCheckoutHasItsOwnSessionTarget() {
        val transport = FixtureTransport(withWorktree = true)
        runComposeUiTest {
            setContent { Studio(transport, NodeConnection("http://localhost", "fixture"), {}, "macos") }
            onNodeWithContentDescription("Sessions").performClick()
            onAllNodesWithContentDescription("New session")[0].performClick()
            onAllNodesWithText("Local repo")[1].performClick()
            onNodeWithText("Active checkout").performClick()
            onNodeWithText("feature/current").assertIsDisplayed()
            onNodeWithText("Start session").performScrollTo().performClick()
            onNodeWithContentDescription("Ask anything, @ to mention agents…").assertIsDisplayed()
        }
        assertTrue(transport.session.text("mode") == "checkout")
        assertTrue(transport.session.text("branch") == "feature/current")
    }

    @Test
    fun composerSwitchesModelAndSendsAnAttachmentWithoutText() {
        val transport = FixtureTransport(withWorktree = true)
        val attachment = obj("name" to JsonPrimitive("sample.pdf"), "kind" to JsonPrimitive("file"),
            "files" to JsonArray(listOf(fields("path" to "sample.pdf", "data" to "Zml4dHVyZQ=="))))
        runDesktopComposeUiTest(1440, 900) {
            setContent {
                Studio(transport, NodeConnection("http://localhost", "fixture"), {}, "macos", pickAttachment = { attachment })
            }
            onNodeWithContentDescription("Sessions").performClick()
            onNodeWithText("Repository session").performClick()
            onNodeWithContentDescription("Change model").performClick()
            onNodeWithText("Model B").performClick()
            onNodeWithText("Model B").assertIsDisplayed()
            onNodeWithText("Attach").assertIsDisplayed()
            assertTrue(onNodeWithContentDescription("Ask anything, @ to mention agents…").fetchSemanticsNode().size.height >= 60)
            assertTrue(onNodeWithContentDescription("Add attachments").fetchSemanticsNode().size.height >= 44)
            onNodeWithContentDescription("Add attachments").performClick()
            onNodeWithText("Images, PDFs, and documents").assertIsDisplayed()
            onNodeWithText("Add folder").assertIsDisplayed()
            onNodeWithText("Add file").performClick()
            onNodeWithText("sample.pdf").assertIsDisplayed()
            onNodeWithContentDescription("Dark theme").performClick()
            onNodeWithContentDescription("Send message").performClick()
            onNodeWithContentDescription("Remove sample.pdf").assertDoesNotExist()
        }
        assertTrue(transport.selectedModel == "b")
        assertTrue(transport.sentAttachments.single() == attachment)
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
            onNodeWithText("func ready() bool { return true }").assertIsDisplayed()
            assertTrue(onAllNodesWithText("Rhea").fetchSemanticsNodes().size >= 2)
            onNodeWithText("Ran 2 steps").assertIsDisplayed()
            onNodeWithText("Ran 2 steps").performClick()
            onNodeWithText("Failed · exit 1").assertIsDisplayed()
            onNodeWithText("cat: missing.txt: No such file or directory").assertIsDisplayed()
            onNodeWithText("Ran 2 steps").performClick()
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
    fun mouseWheelScrollsConversationFromTheEmptyGutter() {
        runDesktopComposeUiTest(1800, 900) {
            setContent {
                Studio(FixtureTransport(withWorktree = true, longHistory = true), NodeConnection("http://localhost", "fixture"), {}, "macos")
            }
            onNodeWithContentDescription("Sessions").performClick()
            onNodeWithText("Repository session").performClick()
            val conversation = onNodeWithContentDescription("Conversation history")
            assertTrue(conversation.fetchSemanticsNode().size.width > 816)
            fun position() = conversation.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value()
            waitUntil(timeoutMillis = 5_000) { position() > 0f }
            val before = position()
            conversation.performMouseInput {
                moveTo(Offset(5f, center.y))
                scroll(-20f)
            }
            waitUntil(timeoutMillis = 5_000) { position() < before }
        }
    }

    @Test
    fun rendersMermaidAndTogglesOriginalSource() {
        if (System.getenv("LEGOS_MERMAID_RENDERER").isNullOrBlank()) return
        runDesktopComposeUiTest(1440, 900) {
            setContent {
                CompositionLocalProvider(MermaidRenderer provides ::renderDesktopMermaid) {
                    Studio(FixtureTransport(withWorktree = true, diagram = true), NodeConnection("http://localhost", "fixture"), {}, "macos")
                }
            }
            onNodeWithContentDescription("Sessions").performClick()
            onNodeWithText("Repository session").performClick()
            waitUntil(timeoutMillis = 10_000) { onAllNodesWithContentDescription("Mermaid diagram").fetchSemanticsNodes().isNotEmpty() }
            onNodeWithContentDescription("Mermaid diagram").assertIsDisplayed()
            onNodeWithText("Show source").performClick()
            onNodeWithText("sequenceDiagram").assertIsDisplayed()
            onNodeWithContentDescription("Mermaid diagram").assertDoesNotExist()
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

    private class FixtureTransport(private val withWorktree: Boolean = false, private var researchRunning: Boolean = false,
        private val longHistory: Boolean = false, private val diagram: Boolean = false) : DaemonTransport {
        private val researchEvents = Channel<JsonObject>(Channel.BUFFERED)
        var repository = obj()
            private set
        var session = obj()
            private set
        var firstPrompt = ""
            private set
        var selectedModel = "a"
            private set
        var sentAttachments = emptyList<JsonObject>()
            private set

        override suspend fun request(node: String, token: String, path: String, body: JsonObject?, key: String, method: String): DaemonReply {
            val value = when (path.substringBefore('?')) {
                "/spaces" -> rows(fields("id" to "spc_fixture", "name" to "Build studio"))
                "/engines" -> rows(fields("id" to "eng_claude", "name" to "Claude Code", "command" to "claude-agent-acp", "status" to "ready"))
                "/permission-rules" -> rows(fields("id" to "rul_1", "agent_id" to "agt_fixture", "space_id" to "spc_fixture",
                    "engine_id" to "eng_claude", "pattern" to "cat > main.go <<'EOF'\npackage main\nEOF"))
                "/agents" -> rows(obj("id" to JsonPrimitive("agt_fixture"), "name" to JsonPrimitive("Rhea"), "ready" to JsonPrimitive(true),
                    "can_lead" to JsonPrimitive(true), "engine_id" to JsonPrimitive("eng_claude")))
                "/spaces/spc_fixture/sources" -> {
                    check(method == "POST")
                    repository = JsonObject(checkNotNull(body) + mapOf(
                        "id" to JsonPrimitive("src_fixture"), "base_branch" to JsonPrimitive("develop")))
                    repository
                }
                "/sources/src_fixture/branches" -> rows(fields("name" to "develop"), fields("name" to "main"))
                "/sources/src_repo/branches" -> JsonObject(rows(fields("name" to "main"), fields("name" to "feature/current"),
                    fields("name" to "session/local", "worktree_id" to "wt_fixture")) + ("current_branch" to JsonPrimitive("feature/current")))
                "/spaces/spc_fixture/sessions" -> {
                    check(method == "POST")
                    session = checkNotNull(body)
                    JsonObject(session + ("id" to JsonPrimitive("ses_new")) + ("space_id" to JsonPrimitive("spc_fixture")))
                }
                "/sessions/ses_new/messages" -> {
                    if (method == "POST") firstPrompt = checkNotNull(body).text("text")
                    rows()
                }
                "/sessions/ses_research" -> obj("busy" to JsonPrimitive(researchRunning))
                "/sessions/ses_research/stop" -> {
                    check(method == "POST" && researchRunning)
                    researchRunning = false
                    researchEvents.send(obj("op" to JsonPrimitive("event"), "type" to JsonPrimitive("session.typing"),
                        "topic" to JsonPrimitive("session:ses_research"), "data" to obj("on" to JsonPrimitive(false))))
                    obj()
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
                    if (method == "POST") sentAttachments = checkNotNull(body).rows("attachments")
                    val author = fields("kind" to "agent", "agent_id" to "agt_fixture")
                    fun message(id: String, part: JsonObject) =
                        obj("id" to JsonPrimitive(id), "author" to author, "parts" to JsonArray(listOf(part)))
                    val messages = listOf(
                        message("msg_tool_1", fields("type" to "tool", "title" to "Read source", "status" to "completed")),
                        message("msg_tool_2", fields("type" to "tool", "title" to "cat missing.txt", "kind" to "execute",
                            "status" to "failed", "exit_code" to "1", "output" to "cat: missing.txt: No such file or directory")),
                        message("msg_text", fields("type" to "text", "text" to
                            if (diagram) "```mermaid\nsequenceDiagram\nparticipant A as Client\nparticipant B as Ledger\nA->>B: Record payment\nloop Until reconciled\nB-->>A: Report status\nend\n```"
                            else "### Architecture\n\n| Piece | Path |\n| --- | --- |\n| **Core** | `cmd/server` |\n\n```go\nfunc ready() bool { return true }\n```")),
                    )
                    val history = if (longHistory) (1..28).map { message("msg_history_$it", fields("type" to "text", "text" to "Earlier message $it")) } else emptyList()
                    rows(*(history + messages).toTypedArray())
                }
                "/sessions/ses_worktree/model" -> {
                    if (method == "POST") selectedModel = checkNotNull(body).text("model_id")
                    obj("current_model_id" to JsonPrimitive(selectedModel),
                        "items" to JsonArray(listOf(fields("id" to "a", "name" to "Model A"), fields("id" to "b", "name" to "Model B"))))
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

        override fun events(connection: NodeConnection, topics: List<String>, after: Long) = flow {
            emit(fields("op" to "welcome"))
            if ("session:ses_research" in topics) {
                for (event in researchEvents) emit(event)
            }
            awaitCancellation()
        }
        override fun encode(value: String) = value
        override fun requestId() = "fixture-key"
        private fun rows(vararg items: JsonObject) = obj("items" to JsonArray(items.toList()))
    }
}
