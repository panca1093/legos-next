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
    val lang = contents.value?.text("language").orEmpty()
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
                                '+' -> c.ok
                                '-' -> c.err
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

private val shellTokens = Regex("""(#[^\n]*$)|("(?:\\.|[^"\\])*"|'[^']*')|\b(if|then|else|elif|fi|case|esac|for|while|do|done|function|in|exit|return|export|set|exec)\b|(\${'$'}\{[^}]+}|\${'$'}[a-zA-Z_][a-zA-Z_0-9]*)""")
private val codeTokens = Regex("""(//[^\n]*$)|("(?:\\.|[^"\\])*"|'[^']*'|`[^`]*`)|\b(package|import|func|return|if|else|nil|null|true|false|type|interface|struct|const|let|var|module|go|require|class|def|async|await)\b|\b(error|err|string|int|int64|bool|Context|HandlerFunc|ResponseWriter|Request)\b""")
private val configTokens = Regex("""(#[^\n]*$)|("(?:\\.|[^"\\])*"|'[^']*')|\b(true|false|null)\b|\b\d+(?:\.\d+)?\b""")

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
                    val syntax = when (language) {
                        "sh", "bash", "zsh", "shell" -> shellTokens
                        "yaml", "yml", "json", "toml" -> configTokens
                        "go", "mod", "js", "ts", "tsx", "jsx", "java", "kt", "kts", "rs" -> codeTokens
                        else -> null
                    }
                    var offset = 0
                    syntax?.findAll(clean)?.forEach { token ->
                        append(clean.substring(offset, token.range.first))
                        val color = when {
                            token.groups[1] != null -> c.comment
                            token.groups[2] != null -> c.string
                            token.groups[3] != null -> c.accent
                            else -> c.codeType
                        }
                        withStyle(SpanStyle(color = color)) { append(token.value) }
                        offset = token.range.last + 1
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
