package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

@OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@Composable
internal fun Editor(state: StudioState, tab: StudioTab, openTab: (StudioTab) -> Unit) {
    val c = StudioTheme.current
    val file = tab.kind == TabKind.File
    var diff by remember(tab.id) { mutableStateOf(!file) }
    var loadPatch by remember(tab.id) { mutableStateOf(!file) }
    val contents = apiData(tab.id) {
        if (file) state.api.get("/worktrees/${tab.tree}/file?path=${state.api.path(tab.path)}").value else obj()
    }
    val patch = apiData(tab.id, loadPatch, state.liveRevision) {
        if (!loadPatch) "" else {
            val files = state.api.get("/worktrees/${tab.tree}/diff").value.rows("files")
            if (file) files.firstOrNull { it.text("path") == tab.path }?.text("patch").orEmpty()
            else files.joinToString("\n") { it.text("patch") }
        }
    }
    val text = if (diff) patch.value else contents.value?.text("content")
    val lang = contents.value?.text("language").orEmpty().ifBlank { languageOf(tab.path) }
    val rows = remember(text, diff) {
        when {
            text == null -> emptyList()
            diff -> diffRows(text)
            else -> text.lineSequence().mapIndexed { index, line -> EditorRow("", (index + 1).toString(), ' ', line) }.toList()
        }
    }
    val space = state.trees[tab.space]
    val worktree = space?.worktrees?.firstOrNull { it.id() == tab.tree }
    val repo = space?.sources?.firstOrNull { it.id() == worktree?.text("source_id") }
    val session = state.tabs.firstOrNull { it.kind == TabKind.Session && it.id == tab.parentSession }
        ?: space?.sessions?.firstOrNull { it.id() == tab.parentSession || it.text("worktree_id") == tab.tree }?.sessionTab()
    var line by remember(tab.id, tab.line) { mutableIntStateOf(tab.line ?: 1) }
    var copied by remember(tab.id) { mutableStateOf(false) }
    LaunchedEffect(copied) { if (copied) { delay(1500); copied = false } }
    @Suppress("DEPRECATION")
    val clipboard = LocalClipboardManager.current
    Column(Modifier.fillMaxSize().background(c.surface)) {
        FlowRow(Modifier.fillMaxWidth().padding(horizontal = 19.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween, verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Row(Modifier.heightIn(min = 29.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                LineIcon(Glyph.File, c.accent, 15)
                val path = listOf(repo?.text("name").orEmpty(), tab.path.ifBlank { "Worktree changes" }).filter { it.isNotBlank() }
                StudioLabel(path.joinToString(" / "), 12, c.ink, code = true, lines = 1)
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                worktree?.text("branch")?.takeIf { it.isNotBlank() }?.let { branch ->
                    LineIcon(Glyph.Branch, c.muted, 13)
                    StudioLabel(branch, 11, c.muted, code = true, lines = 1, modifier = Modifier.widthIn(max = 125.dp))
                }
                if (file) {
                    Row(Modifier.background(c.header, studioControl).border(1.dp, c.line, studioControl).padding(3.dp)) {
                        EditorMode("Source", !diff) { diff = false }
                        EditorMode("Unified diff", diff) { loadPatch = true; diff = true }
                    }
                }
                Row(Modifier.clip(studioControl).border(1.dp, c.line, studioControl).clickable(enabled = text != null, role = Role.Button) {
                    clipboard.setText(AnnotatedString(text.orEmpty()))
                    copied = true
                }.padding(horizontal = 8.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    LineIcon(if (copied) Glyph.Check else Glyph.Copy, if (copied) c.ok else c.muted, 14)
                    StudioLabel(if (copied) "Copied" else "Copy", 11, c.body)
                }
            }
        }
        Rule()
        val error = if (diff) patch.problem else contents.problem
        when {
            error.isNotBlank() -> StudioLabel(error, 13, c.warn, modifier = Modifier.weight(1f).padding(16.dp))
            text == null -> StudioLabel("Loading…", 12, c.muted, modifier = Modifier.weight(1f).padding(16.dp))
            rows.isEmpty() -> StudioLabel("No changes from the base.", 13, c.muted, modifier = Modifier.weight(1f).padding(16.dp))
            else -> CodeViewport(rows, diff, lang, line, tab, Modifier.weight(1f)) { line = it }
        }
        Rule()
        FlowRow(Modifier.fillMaxWidth().background(c.header).padding(horizontal = 17.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.SpaceBetween, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(Modifier.heightIn(min = 25.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!diff && text != null) StudioLabel("Ln $line · ${rows.size} lines", 11, c.muted, code = true)
                val language = when (lang) {
                    "sh", "bash", "zsh" -> "Shell"
                    "go" -> "Go"
                    "md" -> "Markdown"
                    "" -> ""
                    else -> lang.uppercase()
                }
                if (language.isNotEmpty()) StudioLabel(language, 11, c.muted, code = true)
                StudioLabel("UTF-8 · Read only", 11, c.muted, code = true)
            }
            if (session != null) {
                StudioLabel("Back to session thread", 12, c.accent, modifier = Modifier
                    .clip(studioControl).clickable(role = Role.Button) { openTab(session) }.padding(horizontal = 6.dp, vertical = 5.dp))
            }
        }
    }
}

@Composable
private fun EditorMode(label: String, selected: Boolean, onClick: () -> Unit) {
    val c = StudioTheme.current
    Box(Modifier.clip(studioControl).background(if (selected) c.surface else Color.Transparent)
        .clickable(role = Role.Tab, onClick = onClick).padding(horizontal = 8.dp, vertical = 4.dp)) {
        StudioLabel(label, 11, if (selected) c.ink else c.muted, bold = selected)
    }
}

private data class EditorRow(val old: String, val new: String, val marker: Char, val text: String)

private val hunk = Regex("""^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@""")

private fun diffRows(patch: String): List<EditorRow> {
    if (patch.isEmpty()) return emptyList()
    var old = 0
    var new = 0
    var inHunk = false
    return patch.trimEnd('\n').lineSequence().map { text ->
        val header = hunk.find(text)
        if (header != null) {
            old = header.groupValues[1].toIntOrNull() ?: 0
            new = header.groupValues[2].toIntOrNull() ?: 0
            inHunk = true
            EditorRow("", "", '@', text)
        } else {
            if (text.startsWith("diff --git ")) inHunk = false
            val marker = text.firstOrNull() ?: '\u0000'
            if (inHunk && marker in " +-") {
                val before = if (marker == '+') "" else (old++).toString()
                val after = if (marker == '-') "" else (new++).toString()
                val content = if (marker == ' ') text.drop(1) else text
                EditorRow(before, after, marker, content)
            } else EditorRow("", "", '\u0000', text)
        }
    }.toList()
}

@Composable
private fun CodeViewport(
    rows: List<EditorRow>, diff: Boolean, language: String, line: Int, tab: StudioTab, modifier: Modifier, select: (Int) -> Unit,
) {
    val c = StudioTheme.current
    val scroll = rememberLazyListState()
    val longest = remember(rows) { rows.maxOf { it.text.length + 3 * it.text.count { ch -> ch == '\t' } }.coerceAtMost(2600) }
    LaunchedEffect(tab.id, tab.line, diff, rows.size) {
        if (!diff) tab.line?.takeIf { it in 1..rows.size }?.let { scroll.requestScrollToItem(it - 1) }
    }
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val width = maxWidth.coerceAtLeast(((if (diff) 108 else 65) + longest * 9).dp)
        SelectionContainer {
            LazyColumn(Modifier.horizontalScroll(rememberScrollState()).width(width).fillMaxHeight(), state = scroll,
                contentPadding = PaddingValues(vertical = 9.dp)) {
                items(rows) { row ->
                    val selected = !diff && row.new.toIntOrNull() == line
                    val tint = when {
                        selected -> c.selected
                        row.marker == '+' -> c.ok.copy(alpha = 0.1f)
                        row.marker == '-' -> c.err.copy(alpha = 0.10f)
                        row.marker == '@' -> c.header
                        else -> c.surface
                    }
                    Row(Modifier.fillMaxWidth().height(24.dp).background(tint)
                        .then(if (diff) Modifier else Modifier.clickable(role = Role.Button) { row.new.toIntOrNull()?.let(select) }),
                        verticalAlignment = Alignment.CenterVertically) {
                        if (diff) CodeGutter(row.old, c.muted)
                        CodeGutter(row.new, c.muted)
                        Box(Modifier.padding(start = 9.dp, end = 12.dp)) {
                            val color = when (row.marker) {
                                '@' -> c.accent
                                '\u0000' -> c.muted
                                else -> null
                            }
                            SourceText(row.text, language, 13, 24, color)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun CodeGutter(number: String, color: Color) {
    val mono = StudioTypography.current.mono
    BasicText(number, Modifier.width(47.dp).padding(end = 10.dp),
        style = TextStyle(color = color, fontFamily = mono, fontSize = 11.sp, textAlign = TextAlign.End))
}

internal enum class Token { Comment, Text, Keyword, Number, Name }

private class Syntax(comment: String, keywords: String, name: String = """[A-Z]\w*|[a-zA-Z_]\w*(?=\()""", ignoreCase: Boolean = false) {
    val regex = Regex("""($comment)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`[^`]*`)|\b($keywords)\b|\b(\d[\w.]*)|($name)""",
        if (ignoreCase) setOf(RegexOption.IGNORE_CASE) else emptySet())
}

private const val braceKeywords = "abstract|as|async|await|break|case|catch|chan|class|const|continue|data|def|default|defer|do|else|enum|" +
    "export|extends|fallthrough|false|final|finally|fn|for|from|fun|func|function|go|goto|if|impl|implements|import|in|interface|" +
    "internal|is|let|map|match|mod|mut|new|nil|null|object|open|override|package|private|protected|pub|public|range|return|select|" +
    "self|sealed|static|struct|super|switch|this|throw|throws|trait|true|try|type|typealias|typeof|val|var|void|when|where|while|yield"
private val braces = Syntax("""//.*|/\*.*?\*/""", braceKeywords,
    """[A-Z]\w*|[a-zA-Z_]\w*(?=\()|\b(?:string|error|int|int64|uint|bool|byte|rune|any|float64|double|char|usize|str)\b""")
private val python = Syntax("#.*", "and|as|assert|async|await|break|class|continue|def|del|elif|else|except|False|finally|for|from|global|" +
    "if|import|in|is|lambda|None|nonlocal|not|or|pass|raise|return|self|True|try|while|with|yield")
private val ruby = Syntax("#.*", "begin|class|def|do|else|elsif|end|ensure|false|if|module|nil|require|rescue|return|self|then|true|unless|until|when|while|yield")
private val shell = Syntax("#.*", "case|do|done|elif|else|esac|exec|exit|export|fi|for|function|if|in|local|return|set|then|while",
    """\${'$'}\{[^}]+}|\${'$'}[a-zA-Z_]\w*""")
private val config = Syntax("#.*|//.*", "true|false|null|yes|no", """[\w.-]+(?=\s*[:=])""")
private val sql = Syntax("--.*", "add|all|alter|and|as|asc|begin|by|case|commit|create|delete|desc|distinct|drop|else|end|exists|foreign|from|" +
    "group|having|if|in|index|inner|insert|into|is|join|key|left|limit|not|null|offset|on|or|order|outer|primary|references|right|select|" +
    "set|table|then|union|update|values|when|where|with", """[a-zA-Z_]\w*(?=\()""", ignoreCase = true)
private val css = Syntax("""/\*.*?\*/""", "important", """[\w-]+(?=\s*:)|[.#][\w-]+""")
private val markup = Syntax("<!--.*?-->", "DOCTYPE", """(?<=</?)[\w:-]+|[\w:-]+(?==)""")

private fun syntaxFor(language: String) = when (language.lowercase()) {
    "go", "mod", "js", "mjs", "cjs", "jsx", "ts", "tsx", "javascript", "typescript", "java", "kt", "kts", "kotlin", "swift",
    "rs", "rust", "c", "h", "cc", "cpp", "hpp", "cs", "dart", "scala", "groovy", "gradle", "php", "proto" -> braces
    "py", "python" -> python
    "rb", "ruby" -> ruby
    "sh", "bash", "zsh", "shell", "fish", "makefile", "dockerfile", "env" -> shell
    "yaml", "yml", "json", "toml", "ini", "cfg", "conf", "properties" -> config
    "sql" -> sql
    "css", "scss", "less" -> css
    "html", "htm", "xml", "svg", "vue" -> markup
    else -> null
}

// Spans of one source line; a pure function so it can be tested without composition.
internal fun syntaxSpans(line: String, language: String): List<Pair<IntRange, Token>> =
    syntaxFor(language)?.regex?.findAll(line)?.map { token ->
        token.range to when {
            token.groups[1] != null -> Token.Comment
            token.groups[2] != null -> Token.Text
            token.groups[3] != null -> Token.Keyword
            token.groups[4] != null -> Token.Number
            else -> Token.Name
        }
    }?.toList().orEmpty()

internal fun languageOf(path: String): String {
    val name = path.substringAfterLast('/')
    return when {
        name.equals("Makefile", ignoreCase = true) -> "makefile"
        name.startsWith("Dockerfile") -> "dockerfile"
        name.startsWith(".env") -> "env"
        else -> name.substringAfterLast('.', "")
    }
}

@Composable
internal fun SourceText(line: String, language: String, size: Int, height: Int, overrideColor: Color? = null) {
    val c = StudioTheme.current
    val mono = StudioTypography.current.mono
    val text = remember(line, language, c, overrideColor) {
        val clean = line.replace("\t", "    ")
        buildAnnotatedString {
            when {
                overrideColor != null -> append(clean)
                language in setOf("md", "markdown") && clean.trimStart().startsWith('#') ->
                    withStyle(SpanStyle(color = c.accent)) { append(clean) }
                else -> {
                    var offset = 0
                    syntaxSpans(clean, language).forEach { (range, token) ->
                        append(clean.substring(offset, range.first))
                        val color = when (token) {
                            Token.Comment -> c.comment
                            Token.Text, Token.Number -> c.string
                            Token.Keyword -> c.accent
                            Token.Name -> c.codeType
                        }
                        withStyle(SpanStyle(color = color)) { append(clean.substring(range)) }
                        offset = range.last + 1
                    }
                    append(clean.substring(offset))
                }
            }
            if (clean.isEmpty()) append(' ')
        }
    }
    BasicText(text, style = TextStyle(color = overrideColor ?: c.ink, fontFamily = mono, fontSize = size.sp, lineHeight = height.sp),
        softWrap = false, maxLines = 1)
}
