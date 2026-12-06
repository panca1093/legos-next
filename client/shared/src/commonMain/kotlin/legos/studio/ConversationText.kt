package legos.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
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
import org.intellij.markdown.MarkdownElementTypes as Element
import org.intellij.markdown.MarkdownTokenTypes as Token
import org.intellij.markdown.ast.ASTNode
import org.intellij.markdown.flavours.gfm.GFMElementTypes as Gfm
import org.intellij.markdown.flavours.gfm.GFMFlavourDescriptor
import org.intellij.markdown.flavours.gfm.GFMTokenTypes as GfmToken
import org.intellij.markdown.parser.CancellationToken
import org.intellij.markdown.parser.MarkdownParser

@Composable
internal fun ConversationText(text: String) {
    val source = remember(text) { text.replace("\r\n", "\n").replace('\r', '\n') }
    val root = remember(source) { MarkdownParser(GFMFlavourDescriptor(), cancellationToken = CancellationToken.NonCancellable)
            .buildMarkdownTreeFromString(source as CharSequence) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(9.dp)) {
        root.children.filter { it.type != Token.EOL && it.type != Token.WHITE_SPACE }.forEach { MarkdownBlock(it, source) }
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
            val lines = node.slice(source).lines().let { literal ->
                if (node.type == Element.CODE_FENCE) {
                    val fence = literal.first().trimStart().takeWhile { it == '`' || it == '~' }
                    literal.drop(1).let { body ->
                        if (body.lastOrNull()?.trim()?.let { it.startsWith(fence) && it.all { ch -> ch == fence.firstOrNull() } } == true) body.dropLast(1)
                        else body
                    }
                } else literal.map { it.removePrefix("    ") }
            }
            Column(Modifier.fillMaxWidth().clip(studioControl).background(c.header).border(1.dp, c.line, studioControl)) {
                if (language.isNotEmpty()) StudioLabel(language, 11, c.muted, code = true, modifier = Modifier.padding(9.dp))
                Column(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 7.dp)) {
                    lines.forEach { SourceText(it, language, 12, 20) }
                }
            }
        }
        Element.LINK_DEFINITION -> Unit
        else -> StudioLabel(node.slice(source), 14, c.body)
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
            inline(node, source, c, SpanStyle(fontFamily = type.mono, background = c.header, color = c.ink))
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
        Element.STRONG -> withStyle(SpanStyle(fontWeight = FontWeight.SemiBold, color = colors.ink)) { children(setOf(Token.EMPH)) }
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
