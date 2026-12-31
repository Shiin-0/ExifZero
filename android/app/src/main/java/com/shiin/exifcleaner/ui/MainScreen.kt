package com.shiin.exifcleaner.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.material3.FilterChip
import com.shiin.exifcleaner.GpsCoords
import com.shiin.exifcleaner.PhotoMetadata
import com.shiin.exifcleaner.ProcessReport
import com.shiin.exifcleaner.StripMode
import java.util.Locale

private val GpsBannerBackground = Color(0xFF382C12)
private val RawBannerBackground = Color(0xFF2D3038)
private val SuccessBannerBackground = Color(0xFF173022)
private val ErrorBannerBackground = Color(0xFF3A1C1C)

sealed class SaveStatus {
    data object Idle : SaveStatus()
    data object Saving : SaveStatus()
    data class Success(val message: String, val report: ProcessReport? = null) : SaveStatus()
    data class Error(val message: String, val canFallbackToAll: Boolean = false) : SaveStatus()
}

sealed class UiState {
    data object Empty : UiState()
    data object Loading : UiState()
    data class Loaded(
        val metadata: PhotoMetadata,
        val canStrip: Boolean,
        val stripDisabledReason: String? = null,
        val selectedStripMode: StripMode = StripMode.ALL,
        val saveStatus: SaveStatus = SaveStatus.Idle,
    ) : UiState()
    data class Error(val message: String) : UiState()
}

@Composable
fun MainScreen(
    uiState: UiState,
    onPickPhoto: () -> Unit,
    onSelectStripMode: (StripMode) -> Unit,
    onCleanAndSave: () -> Unit,
    onRetryWithAll: () -> Unit,
) {
    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
    ) { innerPadding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
                .padding(horizontal = 20.dp, vertical = 16.dp),
            contentAlignment = Alignment.Center,
        ) {
            when (uiState) {
                is UiState.Empty -> EmptyContent(onPickPhoto = onPickPhoto)
                is UiState.Loading -> LoadingContent()
                is UiState.Loaded -> LoadedContent(
                    state = uiState,
                    onPickPhoto = onPickPhoto,
                    onSelectStripMode = onSelectStripMode,
                    onCleanAndSave = onCleanAndSave,
                    onRetryWithAll = onRetryWithAll,
                )
                is UiState.Error -> ErrorContent(
                    message = uiState.message,
                    onPickPhoto = onPickPhoto,
                )
            }
        }
    }
}

@Composable
private fun EmptyContent(onPickPhoto: () -> Unit) {
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            text = "ExifZero",
            style = MaterialTheme.typography.headlineMedium,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.onBackground,
        )
        Spacer(modifier = Modifier.height(12.dp))
        Text(
            text = "JPG, PNG, WebP ve RAW görüntüleme — tüm işlemler cihazda çevrimdışı yapılır.",
            style = MaterialTheme.typography.bodyMedium,
            color = ExifMuted,
            textAlign = TextAlign.Center,
        )
        Spacer(modifier = Modifier.height(28.dp))
        Button(
            onClick = onPickPhoto,
            shape = RoundedCornerShape(10.dp),
        ) {
            Text(text = "Fotoğraf Seç")
        }
    }
}

@Composable
private fun LoadingContent() {
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        CircularProgressIndicator(color = MaterialTheme.colorScheme.primary)
        Spacer(modifier = Modifier.height(16.dp))
        Text(
            text = "Metadata okunuyor...",
            style = MaterialTheme.typography.bodyMedium,
            color = ExifMuted,
        )
    }
}

@Composable
private fun LoadedContent(
    state: UiState.Loaded,
    onPickPhoto: () -> Unit,
    onSelectStripMode: (StripMode) -> Unit,
    onCleanAndSave: () -> Unit,
    onRetryWithAll: () -> Unit,
) {
    val metadata = state.metadata
    val isSaving = state.saveStatus is SaveStatus.Saving

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Dosya başlık kartı
        Card(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(12.dp),
            colors = CardDefaults.cardColors(
                containerColor = MaterialTheme.colorScheme.surface,
            ),
        ) {
            Column(
                modifier = Modifier.padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = metadata.fileName,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = formatFileSize(metadata.fileSizeBytes),
                    style = MaterialTheme.typography.bodySmall,
                    color = ExifMuted,
                )
            }
        }

        // GPS uyarı kutusu
        metadata.gpsCoords?.let { coords ->
            GpsWarningCard(coords = coords)
        }

        // RAW salt okunur banner
        if (metadata.isRaw) {
            WarningBanner(
                text = "RAW formatı — salt okunur görüntüleme, temizleme desteklenmiyor.",
                backgroundColor = RawBannerBackground,
                borderColor = ExifMuted.copy(alpha = 0.5f),
                textColor = ExifAmber,
            )
        }

        // Detaylı EXIF kartı
        Card(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(12.dp),
            colors = CardDefaults.cardColors(
                containerColor = MaterialTheme.colorScheme.surface,
            ),
        ) {
            Column(
                modifier = Modifier.padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = "EXIF Bilgileri",
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.primary,
                )

                if (!metadata.hasExif) {
                    Text(
                        text = "Bu dosyada EXIF verisi bulunamadı.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = ExifMuted,
                    )
                } else {
                    val cameraValue = listOfNotNull(metadata.cameraMake, metadata.cameraModel)
                        .joinToString(" ")
                        .ifBlank { null }

                    DetailRow(label = "Kamera", value = cameraValue)
                    DetailRow(label = "Lens", value = metadata.lensModel)
                    HorizontalDivider(color = ExifSurfaceVariant)
                    DetailRow(label = "ISO", value = metadata.iso)
                    DetailRow(label = "Enstantane", value = metadata.shutterSpeed)
                    DetailRow(label = "Diyafram", value = metadata.aperture)
                    DetailRow(label = "Odak Uzaklığı", value = metadata.focalLength)
                    HorizontalDivider(color = ExifSurfaceVariant)
                    DetailRow(label = "Çekim Tarihi", value = metadata.dateTaken)
                }
            }
        }

        // Temizleme modu / preset seçici
        if (state.canStrip) {
            Card(
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(12.dp),
                colors = CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.surface,
                ),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = "Temizleme Profili",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        StripMode.entries.forEach { mode ->
                            FilterChip(
                                selected = state.selectedStripMode == mode,
                                onClick = { onSelectStripMode(mode) },
                                enabled = !isSaving,
                                label = {
                                    Text(
                                        text = mode.label,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                            )
                        }
                    }
                }
            }
        }

        // Kayıt durum mesajları
        when (val saveStatus = state.saveStatus) {
            is SaveStatus.Success -> {
                val reportText = saveStatus.report?.let { report ->
                    val pct = String.format(Locale.US, "%.1f", report.savedPercent.coerceAtLeast(0.0))
                    "\n${formatFileSize(report.originalSizeBytes)} → ${formatFileSize(report.outputSizeBytes)} · %$pct tasarruf · ${report.durationMs} ms"
                } ?: ""
                WarningBanner(
                    text = saveStatus.message + reportText,
                    backgroundColor = SuccessBannerBackground,
                    borderColor = ExifGreen.copy(alpha = 0.6f),
                    textColor = ExifGreen,
                )
            }
            is SaveStatus.Error -> {
                WarningBanner(
                    text = saveStatus.message,
                    backgroundColor = ErrorBannerBackground,
                    borderColor = ExifRed.copy(alpha = 0.6f),
                    textColor = ExifRed,
                )
                if (saveStatus.canFallbackToAll) {
                    OutlinedButton(
                        onClick = onRetryWithAll,
                        enabled = !isSaving,
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(text = "Tümünü Sil (All) ile Tekrar Dene")
                    }
                }
            }
            SaveStatus.Idle, SaveStatus.Saving -> Unit
        }

        Spacer(modifier = Modifier.height(4.dp))

        // Temizle ve Kaydet butonu
        Button(
            onClick = onCleanAndSave,
            enabled = state.canStrip && !isSaving,
            shape = RoundedCornerShape(10.dp),
            modifier = Modifier
                .fillMaxWidth()
                .height(48.dp),
        ) {
            if (isSaving) {
                CircularProgressIndicator(
                    modifier = Modifier.size(18.dp),
                    strokeWidth = 2.dp,
                    color = MaterialTheme.colorScheme.onPrimary,
                )
                Spacer(modifier = Modifier.width(10.dp))
                Text(text = "Temizleniyor ve kaydediliyor...")
            } else {
                Text(text = "Temizle ve Kaydet")
            }
        }

        if (!state.canStrip && state.stripDisabledReason != null) {
            Text(
                text = state.stripDisabledReason,
                style = MaterialTheme.typography.bodySmall,
                color = ExifMuted,
                textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        OutlinedButton(
            onClick = onPickPhoto,
            enabled = !isSaving,
            shape = RoundedCornerShape(10.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(text = "Yeni Fotoğraf Seç")
        }
    }
}

@Composable
private fun GpsWarningCard(coords: GpsCoords) {
    val formattedCoords = String.format(Locale.US, "%.6f, %.6f", coords.lat, coords.lon)
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        color = GpsBannerBackground,
        border = BorderStroke(1.dp, ExifAmber),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                text = "Konum verisi (GPS) içeriyor",
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = ExifAmber,
            )
            Text(
                text = formattedCoords,
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontFamily.Monospace,
                color = ExifOnBackground,
            )
        }
    }
}

@Composable
private fun WarningBanner(
    text: String,
    backgroundColor: Color,
    borderColor: Color,
    textColor: Color,
) {
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(10.dp),
        color = backgroundColor,
        border = BorderStroke(1.dp, borderColor),
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.bodySmall,
            color = textColor,
            modifier = Modifier.padding(12.dp),
        )
    }
}

@Composable
private fun DetailRow(label: String, value: String?) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.Top,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = ExifMuted,
            modifier = Modifier.weight(0.42f),
        )
        Text(
            text = value?.takeIf { it.isNotBlank() } ?: "—",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
            textAlign = TextAlign.End,
            modifier = Modifier.weight(0.58f),
        )
    }
}

@Composable
private fun ErrorContent(
    message: String,
    onPickPhoto: () -> Unit,
) {
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            text = "Bir hata oluştu",
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
            color = ExifRed,
        )
        Spacer(modifier = Modifier.height(8.dp))
        Text(
            text = message,
            style = MaterialTheme.typography.bodyMedium,
            color = ExifMuted,
            textAlign = TextAlign.Center,
        )
        Spacer(modifier = Modifier.height(24.dp))
        Button(
            onClick = onPickPhoto,
            shape = RoundedCornerShape(10.dp),
        ) {
            Text(text = "Tekrar Fotoğraf Seç")
        }
    }
}

private fun formatFileSize(bytes: Long): String {
    val kb = 1024.0
    val mb = kb * 1024.0
    val gb = mb * 1024.0
    val size = bytes.toDouble()
    return when {
        bytes < 1024L -> "$bytes B"
        size < mb -> String.format(Locale.US, "%.1f KB", size / kb)
        size < gb -> String.format(Locale.US, "%.2f MB", size / mb)
        else -> String.format(Locale.US, "%.2f GB", size / gb)
    }
}
