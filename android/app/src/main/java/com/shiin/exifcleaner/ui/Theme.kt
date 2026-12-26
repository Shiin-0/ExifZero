package com.shiin.exifcleaner.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

val ExifBackground = Color(0xFF14161A)
val ExifSurface = Color(0xFF1E2128)
val ExifSurfaceVariant = Color(0xFF2D3038)
val ExifAccent = Color(0xFF569CD6)
val ExifOnBackground = Color(0xFFE6EDF3)
val ExifMuted = Color(0xFF9BA0AA)
val ExifAmber = Color(0xFFF5B942)
val ExifGreen = Color(0xFF52C47D)
val ExifRed = Color(0xFFE66262)

private val ExifDarkColorScheme = darkColorScheme(
    primary = ExifAccent,
    onPrimary = Color(0xFF0B1218),
    secondary = ExifMuted,
    onSecondary = ExifBackground,
    background = ExifBackground,
    onBackground = ExifOnBackground,
    surface = ExifSurface,
    onSurface = ExifOnBackground,
    surfaceVariant = ExifSurfaceVariant,
    onSurfaceVariant = ExifMuted,
    error = ExifRed,
    onError = Color(0xFF1A0909),
)

@Composable
fun ExifCleanerTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = ExifDarkColorScheme,
        content = content,
    )
}
