package legos.studio

import kotlin.test.Test
import kotlin.test.assertEquals

class SyntaxTest {
    private fun tokens(line: String, language: String) =
        syntaxSpans(line, language).map { (range, token) -> line.substring(range) to token }

    @Test
    fun highlightsCommonLanguages() {
        assertEquals(listOf("func" to Token.Keyword, "main" to Token.Name, "Println" to Token.Name, "\"hi\"" to Token.Text, "// done" to Token.Comment),
            tokens("func main() { fmt.Println(\"hi\") } // done", "go"))
        assertEquals(emptyList(), tokens("x := err", "go"))
        assertEquals(listOf("string" to Token.Name, "error" to Token.Name), tokens("(string, error)", "go"))
        assertEquals(listOf("def" to Token.Keyword, "load" to Token.Name, "return" to Token.Keyword, "None" to Token.Keyword, "# why" to Token.Comment),
            tokens("def load(): return None  # why", "python"))
        assertEquals(listOf("name" to Token.Name, "\"legos\"" to Token.Text), tokens("name: \"legos\"", "yaml"))
        assertEquals(listOf("SELECT" to Token.Keyword, "FROM" to Token.Keyword, "10" to Token.Number),
            tokens("SELECT id FROM runs LIMIT 10", "sql").filter { it.first != "LIMIT" })
        assertEquals(listOf("\$HOME" to Token.Name), tokens("echo \$HOME", "sh"))
        assertEquals(listOf("val" to Token.Keyword, "Color" to Token.Name, "0xff" to Token.Number), tokens("val c = Color(0xff)", "kt"))
        assertEquals(emptyList(), syntaxSpans("plain text", "txt"))
    }

    @Test
    fun detectsLanguageFromPath() {
        assertEquals("go", languageOf("cmd/server/main.go"))
        assertEquals("makefile", languageOf("Makefile"))
        assertEquals("dockerfile", languageOf("deploy/Dockerfile"))
        assertEquals("", languageOf("LICENSE"))
    }
}
