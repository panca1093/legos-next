package legos.studio

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import org.intellij.markdown.MarkdownElementTypes as Element
import org.intellij.markdown.MarkdownTokenTypes as Token
import org.intellij.markdown.ast.ASTNode
import org.intellij.markdown.flavours.gfm.GFMElementTypes as Gfm
import org.intellij.markdown.flavours.gfm.GFMFlavourDescriptor
import org.intellij.markdown.flavours.gfm.GFMTokenTypes as GfmToken
import org.intellij.markdown.parser.CancellationToken
import org.intellij.markdown.parser.MarkdownParser

internal val MermaidRenderer = staticCompositionLocalOf<(suspend (String, Boolean) -> ImageBitmap?)?> { null }

@Composable
internal fun ConversationText(text: String) {
    val source = remember(text) { text.replace("\r\n", "\n").replace('\r', '\n') }
    val root = remember(source) { MarkdownParser(GFMFlavourDescriptor(), cancellationToken = CancellationToken.NonCancellable)
            .buildMarkdownTreeFromString(source as CharSequence) }
    val blocks = root.children.filter { it.type != Token.EOL && it.type != Token.WHITE_SPACE }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(9.dp)) {
        blocks.forEachIndexed { index, node ->
            if (index == 0 && node.type == Element.PARAGRAPH && node.slice(source).startsWith("Warning: Model metadata for ")) {
                val c = StudioTheme.current
                Row(Modifier.fillMaxWidth().background(c.warnSurface, studioControl).border(1.dp, c.warnBorder, studioControl).padding(9.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    LineIcon(Glyph.Warning, c.warn, 14)
                    Box(Modifier.weight(1f)) { MarkdownLine(node, source, size = 12) }
                }
            } else MarkdownBlock(node, source)
        }
    }
}

@Composable
private fun MarkdownBlock(node: ASTNode, source: String) {
    val c = StudioTheme.current
    when (node.type) {
        Element.PARAGRAPH -> MarkdownLine(node, source)
        Element.ATX_1, Element.ATX_2, Element.ATX_3, Element.ATX_4, Element.ATX_5, Element.ATX_6, Element.SETEXT_1, Element.SETEXT_2 -> {
            node.children.firstOrNull { it.type == Token.ATX_CONTENT || it.type == Token.SETEXT_CONTENT }?.let {
                MarkdownLine(it, source, bold = true, size = if (node.type == Element.ATX_1 || node.type == Element.SETEXT_1) 19 else 16)
            }
        }
        Element.ORDERED_LIST, Element.UNORDERED_LIST -> Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
            node.children.filter { it.type == Element.LIST_ITEM }.forEach { item ->
                val number = item.children.firstOrNull { it.type == Token.LIST_NUMBER }?.slice(source)?.trim()
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    StudioLabel(number ?: "•", 13, c.muted, modifier = Modifier.widthIn(min = 12.dp))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                        item.children.filter { child ->
                            child.type != Token.LIST_BULLET && child.type != Token.LIST_NUMBER &&
                                child.type != Token.EOL && child.type != Token.WHITE_SPACE
                        }.forEach { MarkdownBlock(it, source) }
                    }
                }
            }
        }
        Gfm.TABLE -> MarkdownTable(node, source)
        Token.HORIZONTAL_RULE -> Rule()
        Element.BLOCK_QUOTE -> Column(Modifier.fillMaxWidth().background(c.header, studioControl).padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(5.dp)) {
            node.children.filter { it.type != Token.BLOCK_QUOTE && it.type != Token.EOL && it.type != Token.WHITE_SPACE }
                .forEach { MarkdownBlock(it, source) }
        }
        Element.CODE_FENCE, Element.CODE_BLOCK -> {
            val language = node.children.firstOrNull { it.type == Token.FENCE_LANG }?.slice(source)?.trim()?.substringBefore(' ').orEmpty()
            val literal = node.slice(source).trimEnd('\n').lines()
            val fence = if (node.type == Element.CODE_FENCE) literal.first().trimStart().takeWhile { it == '`' || it == '~' } else ""
            val last = literal.last().trim()
            val closed = fence.isNotEmpty() && literal.size > 1 && last.startsWith(fence) && last.all { it == fence.first() }
            val lines = when {
                closed -> literal.drop(1).dropLast(1)
                fence.isNotEmpty() -> literal.drop(1)
                else -> literal.map { it.removePrefix("    ") }
            }
            val code = lines.joinToString("\n")
            if (language.equals("mermaid", ignoreCase = true) && closed) MermaidDiagram(code)
            else Column(Modifier.fillMaxWidth().clip(studioControl).background(c.surface).border(1.dp, c.line, studioControl)) {
                Row(Modifier.fillMaxWidth().background(c.header).padding(horizontal = 12.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    LineIcon(Glyph.File, c.muted, 13)
                    StudioLabel(language.ifBlank { "Code" }, 11, c.muted, code = language.isNotEmpty())
                }
                Rule()
                CodeLines(code, language, Modifier.padding(horizontal = 12.dp, vertical = 8.dp))
            }
        }
        Element.LINK_DEFINITION -> Unit
        else -> StudioLabel(node.slice(source), 14, c.body)
    }
}

private data class MermaidResult(val image: ImageBitmap?)

@Composable
private fun MermaidDiagram(source: String) {
    val c = StudioTheme.current
    val dark = c.surface.luminance() < 0.5f
    val renderer = MermaidRenderer.current
    var showSource by remember(source) { mutableStateOf(false) }
    val result by produceState<MermaidResult?>(null, source, dark, renderer) {
        value = null
        value = MermaidResult(try {
            renderer?.invoke(source, dark)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        })
    }
    val diagram = result?.image
    Column(Modifier.fillMaxWidth().clip(studioControl).background(c.surface).border(1.dp, c.line, studioControl)) {
        Row(Modifier.fillMaxWidth().background(c.header).padding(horizontal = 10.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            LineIcon(Glyph.Network, c.accent, 14)
            StudioLabel("Mermaid", 12, c.ink, bold = true, modifier = Modifier.weight(1f))
            if (diagram != null) Action(if (showSource) "Show diagram" else "Show source") { showSource = !showSource }
        }
        Rule()
        when {
            result == null -> StudioLabel("Rendering diagram…", 12, c.muted, modifier = Modifier.padding(12.dp))
            diagram == null -> {
                StudioLabel("Could not render this diagram.", 12, c.muted, modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp))
                CodeLines(source, "mermaid", Modifier.padding(horizontal = 12.dp, vertical = 8.dp))
            }
            showSource -> CodeLines(source, "mermaid", Modifier.padding(horizontal = 12.dp, vertical = 8.dp))
            else -> BoxWithConstraints(Modifier.fillMaxWidth().padding(8.dp)) {
                val width = maxWidth.coerceAtLeast(minOf(660.dp, diagram.width.dp)).coerceAtMost(diagram.width.dp)
                Box(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), contentAlignment = Alignment.Center) {
                    Image(diagram, "Mermaid diagram", Modifier.width(width).aspectRatio(diagram.width.toFloat() / diagram.height))
                }
            }
        }
    }
}

@Composable
internal fun CodeLines(text: String, language: String, modifier: Modifier = Modifier) {
    val c = StudioTheme.current
    Column(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).then(modifier)) {
        text.lines().forEach { line ->
            val color = if (language in setOf("diff", "patch")) when {
                line.startsWith("+") -> c.ok
                line.startsWith("-") -> c.err
                line.startsWith("@@") -> c.accent
                else -> null
            } else null
            SourceText(line, language, 12, 20, color)
        }
    }
}

@Composable
private fun MarkdownTable(table: ASTNode, source: String) {
    val c = StudioTheme.current
    val header = table.children.firstOrNull { it.type == Gfm.HEADER } ?: return
    val columns = header.children.count { it.type == GfmToken.CELL }.coerceAtLeast(1)
    val rows = listOf(header) + table.children.filter { it.type == Gfm.ROW }
    BoxWithConstraints(Modifier.fillMaxWidth().clip(studioControl).border(1.dp, c.line, studioControl)) {
        val width = maxWidth.coerceAtLeast((columns * 112).dp)
        Column(Modifier.horizontalScroll(rememberScrollState()).width(width)) {
            rows.forEachIndexed { index, row ->
                if (index > 0) Rule()
                val cells = row.children.filter { it.type == GfmToken.CELL }
                Row(Modifier.fillMaxWidth().then(if (index == 0) Modifier.background(c.header) else Modifier),
                    horizontalArrangement = Arrangement.spacedBy(1.dp)) {
                    repeat(columns) { column ->
                        Box(Modifier.weight(if (columns > 2 && column == columns - 1) 2f else 1f).padding(9.dp)) {
                            cells.getOrNull(column)?.let { MarkdownLine(it, source, index == 0, size = 13) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun MarkdownLine(node: ASTNode, source: String, bold: Boolean = false, size: Int = 14) {
    val c = StudioTheme.current
    val type = StudioTypography.current
    val text = remember(node, source, c, type) {
        buildAnnotatedString {
            inline(node, source, c, SpanStyle(fontFamily = type.mono, background = c.header, color = c.codeType))
        }.trim()
    }
    BasicText(text, style = TextStyle(color = if (bold) c.ink else c.body, fontFamily = type.prose,
        fontWeight = if (bold) FontWeight.SemiBold else FontWeight.Normal,
        fontSize = size.sp, lineHeight = (size + 9).sp))
}

private fun ASTNode.slice(source: String) = source.substring(startOffset, endOffset)

private fun AnnotatedString.Builder.inline(node: ASTNode, source: String, colors: StudioColors, code: SpanStyle) {
    fun children(exclude: Set<org.intellij.markdown.IElementType> = emptySet()) {
        node.children.filterNot { it.type in exclude }.forEach { inline(it, source, colors, code) }
    }
    when (node.type) {
        Element.STRONG -> withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = colors.ink)) { children(setOf(Token.EMPH)) }
        Element.EMPH -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { children(setOf(Token.EMPH)) }
        Gfm.STRIKETHROUGH -> withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { children(setOf(GfmToken.TILDE)) }
        Element.CODE_SPAN -> {
            val literal = node.slice(source)
            val fence = literal.takeWhile { it == '`' }
            val body = literal.removePrefix(fence).removeSuffix(fence).replace('\n', ' ')
            withStyle(code) {
                append(if (body.startsWith(' ') && body.endsWith(' ') && body.isNotBlank()) body.drop(1).dropLast(1) else body)
            }
        }
        Element.INLINE_LINK -> {
            val label = node.children.firstOrNull { it.type == Element.LINK_TEXT }
            val destination = node.children.firstOrNull { it.type == Element.LINK_DESTINATION }?.slice(source)
                ?.removeSurrounding("<", ">").orEmpty()
            if (label != null && (destination.startsWith("https://", ignoreCase = true) || destination.startsWith("http://", ignoreCase = true))) {
                withLink(LinkAnnotation.Url(destination, TextLinkStyles(style = SpanStyle(color = colors.accent, textDecoration = TextDecoration.Underline)))) {
                    inline(label, source, colors, code)
                }
            } else if (label != null) inline(label, source, colors, code) else append(node.slice(source))
        }
        Element.LINK_TEXT, Element.LINK_LABEL -> children(setOf(Token.LBRACKET, Token.RBRACKET))
        Element.IMAGE, Element.FULL_REFERENCE_LINK, Element.SHORT_REFERENCE_LINK -> {
            val label = node.children.firstOrNull { it.type == Element.LINK_TEXT || it.type == Element.LINK_LABEL }
            if (label != null) inline(label, source, colors, code) else append(node.slice(source))
        }
        Token.HARD_LINE_BREAK -> append('\n')
        Token.EOL -> append('\n')
        else -> if (node.children.isEmpty()) append(node.slice(source)) else children()
    }
}

private fun AnnotatedString.trim(): AnnotatedString {
    val start = text.indexOfFirst { !it.isWhitespace() }
    if (start < 0) return AnnotatedString("")
    return subSequence(start, text.indexOfLast { !it.isWhitespace() } + 1)
}
