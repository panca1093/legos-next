package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject

private data class WorktreeEntry(val path: String, val name: String, val folder: Boolean, val depth: Int)

@Composable
internal fun WorktreeExplorer(state: StudioState, tab: StudioTab?, space: String, modifier: Modifier) {
    val c = StudioTheme.current
    val worktree = tab?.tree.orEmpty()
    if (worktree.isBlank()) {
        StudioLabel("Open a session with a worktree to browse files.", 12, c.muted, modifier = Modifier.padding(16.dp))
        return
    }
    val tree = state.trees[space]
    val workspace = tree?.worktrees?.firstOrNull { it.id() == worktree }
    val repo = tree?.sources?.firstOrNull { it.id() == workspace?.text("source_id") }
    val scope = rememberCoroutineScope()
    val directories = remember(worktree) { mutableStateMapOf<String, List<JsonObject>>() }
    val open = remember(worktree) { mutableStateMapOf<String, Boolean>() }
    val loading = remember(worktree) { mutableStateMapOf<String, Boolean>() }
    val errors = remember(worktree) { mutableStateMapOf<String, String>() }
    var filter by remember(worktree) { mutableStateOf("") }

    suspend fun load(directory: String) {
        if (loading.contains(directory)) return
        loading[directory] = true
        errors.remove(directory)
        try {
            directories[directory] = state.api.get("/worktrees/$worktree/files?path=${state.api.path(directory)}").value.rows("entries")
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            errors[directory] = failure.message ?: "Could not read this folder"
        } finally {
            loading.remove(directory)
        }
    }

    LaunchedEffect(worktree) { load("") }
    LaunchedEffect(worktree, tab?.path) {
        val folders = tab?.path.orEmpty().split('/').dropLast(1)
        var directory = ""
        for (folder in folders) {
            directory = if (directory.isEmpty()) folder else "$directory/$folder"
            open[directory] = true
            if (!directories.contains(directory)) load(directory)
        }
    }

    val query = filter.trim()
    fun visible(inDirectory: String, depth: Int): List<WorktreeEntry> = buildList {
        directories[inDirectory].orEmpty().forEach { entry ->
            val name = entry.text("name")
            val path = if (inDirectory.isEmpty()) name else "$inDirectory/$name"
            val folder = entry.text("kind") == "dir"
            val children = if (folder && open[path] == true) visible(path, depth + 1) else emptyList()
            if (folder || path.contains(query, ignoreCase = true)) {
                add(WorktreeEntry(path, name, folder, depth))
                addAll(children)
            }
        }
    }

    Column(modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(9.dp)) {
        if (repo != null || workspace != null) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                StudioLabel(repo?.text("name").orEmpty(), 14, bold = true, lines = 1, modifier = Modifier.weight(1f))
                LineIcon(Glyph.Branch, c.accent, 13)
                StudioLabel(workspace?.text("branch").orEmpty(), 11, c.muted, code = true, lines = 1, modifier = Modifier.widthIn(max = 135.dp))
            }
        }
        Row(Modifier.fillMaxWidth().height(32.dp).background(c.header, studioControl)
            .border(1.dp, c.line, studioControl).padding(horizontal = 9.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            LineIcon(Glyph.Search, c.muted, 14)
            Input(filter, "Filter files…", { filter = it }, Modifier.weight(1f), framed = false)
        }
        val root = directories[""]
        if (root == null) {
            val error = errors[""]
            if (error == null) StudioLabel("Loading files…", 12, c.muted)
            else {
                StudioLabel(error, 12, c.warn)
                Action("Retry") { scope.launch { load("") } }
            }
        } else if (root.isEmpty()) {
            StudioLabel("This worktree has no files.", 12, c.muted)
        } else {
            val entries = visible("", 0)
            if (entries.isEmpty()) StudioLabel("No files match this filter.", 12, c.muted)
            LazyColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                items(entries, key = { it.path }) { entry ->
                    val expanded = open[entry.path] == true
                    ExplorerRow(entry, expanded, tab?.path == entry.path) {
                        if (entry.folder) {
                            open[entry.path] = !expanded
                            if (!expanded && !directories.contains(entry.path)) scope.launch { load(entry.path) }
                        } else {
                            state.file(worktree, space, entry.path)
                        }
                    }
                    if (expanded && loading.contains(entry.path)) {
                        StudioLabel("Loading…", 11, c.muted, modifier = Modifier.padding(start = (31 + entry.depth * 15).dp))
                    }
                    if (expanded) errors[entry.path]?.let { error ->
                        Action(error, modifier = Modifier.padding(start = (18 + entry.depth * 15).dp)) {
                            scope.launch { load(entry.path) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ExplorerRow(entry: WorktreeEntry, expanded: Boolean, selected: Boolean, open: () -> Unit) {
    val c = StudioTheme.current
    val interaction = remember { MutableInteractionSource() }
    val hover by interaction.collectIsHoveredAsState()
    Row(Modifier.fillMaxWidth().padding(start = (entry.depth * 15).dp).clip(studioControl)
        .background(if (selected) c.selected else if (hover) c.hover else Color.Transparent)
        .then(if (entry.folder) Modifier.semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" } else Modifier)
        .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = open)
        .height(26.dp).padding(horizontal = 5.dp),
        horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
        if (entry.folder) LineIcon(if (expanded) Glyph.ChevronDown else Glyph.ChevronRight, c.muted, 13)
        else if (entry.depth > 0) Spacer(Modifier.width(13.dp))
        LineIcon(if (entry.folder) Glyph.Folder else Glyph.File, if (selected) c.accent else c.muted, 14)
        StudioLabel(entry.name, 12, if (selected) c.accent else c.body, code = true, lines = 1)
    }
}
