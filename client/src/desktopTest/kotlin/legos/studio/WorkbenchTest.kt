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

    private class FixtureTransport : DaemonTransport {
        var repository = obj()
            private set
        var session = obj()
            private set
        var firstPrompt = ""
            private set

        override suspend fun request(node: String, token: String, path: String, body: JsonObject?, key: String, method: String): DaemonReply {
            val value = when (path.substringBefore('?')) {
                "/spaces" -> rows(fields("id" to "spc_fixture", "name" to "Build studio"))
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
                "/spaces/spc_fixture/tree" -> obj("repos" to JsonArray(
                    if (repository.isEmpty()) emptyList() else listOf(obj("source" to repository)),
                ), "loose_sessions" to JsonArray(listOf(
                    fields("id" to "ses_research", "space_id" to "spc_fixture", "title" to "Research brief"),
                    fields("id" to "ses_project", "space_id" to "spc_fixture", "title" to "Project session"),
                )))
                else -> rows()
            }
            return DaemonReply(value)
        }

        override fun events(connection: NodeConnection, topics: List<String>, after: Long) = flowOf(fields("op" to "welcome"))
        override fun encode(value: String) = value
        override fun requestId() = "fixture-key"
        private fun rows(vararg items: JsonObject) = obj("items" to JsonArray(items.toList()))
    }
}
