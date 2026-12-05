package legos.spike

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private val background = Color(0xffeef3f3)
private val surface = Color.White
private val line = Color(0xffe0e9e9)
private val ink = Color(0xff0c1f21)
private val muted = Color(0xff536667)
private val teal = Color(0xff0b6b6e)
private val panel = RoundedCornerShape(18.dp)

@Composable
fun Workspace() {
    BoxWithConstraints(Modifier.fillMaxSize().background(background).padding(12.dp)) {
        val compact = maxWidth < 580.dp
        if (compact) {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Navigation(Modifier.fillMaxWidth(), compact = true)
                EmptySession(Modifier.weight(1f).fillMaxWidth())
            }
        } else {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Navigation(Modifier.width(104.dp), compact = false)
                EmptySession(Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun Navigation(modifier: Modifier, compact: Boolean) {
    val styled = modifier.background(surface, panel).border(1.dp, line, panel).padding(14.dp)
    if (compact) {
        Row(styled, horizontalArrangement = Arrangement.spacedBy(20.dp)) {
            NavigationLabels()
        }
    } else {
        Column(styled, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            NavigationLabels()
        }
    }
}

@Composable
private fun NavigationLabels() {
    Label("Legos", 17, teal, FontWeight.SemiBold)
    Label("Sessions", 13, ink, FontWeight.SemiBold)
    Label("Agents", 13, muted)
    Label("Metrics", 13, muted)
}

@Composable
private fun EmptySession(modifier: Modifier) {
    Box(
        modifier.fillMaxSize().background(surface, panel).border(1.dp, line, panel).padding(24.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Label("New session", 27, ink, FontWeight.SemiBold)
            Label("Ask a question or describe what you want done.", 15, muted)
        }
    }
}

@Composable
private fun Label(text: String, size: Int, color: Color, weight: FontWeight = FontWeight.Normal) {
    BasicText(text, style = TextStyle(color = color, fontSize = size.sp, fontWeight = weight))
}
