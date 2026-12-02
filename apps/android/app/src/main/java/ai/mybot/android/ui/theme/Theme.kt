package ai.mybot.android.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

private val Light = lightColorScheme(
    primary = Color(0xFF2F6F4E),
    onPrimary = Color.White,
    surface = Color(0xFFF7F7F5),
    background = Color(0xFFF7F7F5),
    surfaceVariant = Color(0xFFE9E9E4),
)

private val Dark = darkColorScheme(
    primary = Color(0xFF7FD3A6),
    onPrimary = Color(0xFF06281A),
    surface = Color(0xFF15171A),
    background = Color(0xFF101214),
    surfaceVariant = Color(0xFF23262A),
)

@Composable
fun MybotTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = if (isSystemInDarkTheme()) Dark else Light,
        content = content,
    )
}
