package com.shiin.exifcleaner.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.shiin.exifcleaner.PhotoMetadata
import java.util.Locale

sealed class UiState {
    data object Empty : UiState()
    data object Loading : UiState()
    data class Loaded(val metadata: PhotoMetadata) : UiState()
    data class Error(val message: String) : UiState()
}

@Composable
fun MainScreen(
    uiState: UiState,
    onPickPhoto: () -> Unit,
) {
    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
    ) { innerPadding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
                .padding(horizontal = 24.dp, vertical = 16.dp),
            contentAlignment = Alignment.Center,
        ) {
            when (uiState) {
                is UiState.Empty -> EmptyContent(onPickPhoto = onPickPhoto)
                is UiState.Loading -> LoadingContent()
                is UiState.Loaded -> LoadedContent(
                    metadata = uiState.metadata,
                    onPickPhoto = onPickPhoto,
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
            text = "EXIF Cleaner",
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
    metadata: PhotoMetadata,
    onPickPhoto: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.Top,
    ) {
        Text(
            text = metadata.fileName,
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.onBackground,
        )
        Spacer(modifier = Modifier.height(4.dp))
        Text(
            text = formatFileSize(metadata.fileSizeBytes),
            style = MaterialTheme.typography.bodyMedium,
            color = ExifMuted,
        )
        Spacer(modifier = Modifier.height(16.dp))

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
                    text = "Temel EXIF Özeti",
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                )

                val cameraSummary = listOfNotNull(metadata.cameraMake, metadata.cameraModel)
                    .joinToString(" ")
                    .ifBlank { null }

                SummaryRow("EXIF Durumu", if (metadata.hasExif) "Mevcut" else "Bulunamadı")
                SummaryRow("Dosya Türü", if (metadata.isRaw) "RAW (salt okunur)" else "Standart görsel")
                cameraSummary?.let { SummaryRow("Kamera", it) }
                metadata.lensModel?.let { SummaryRow("Lens", it) }
                metadata.dateTaken?.let { SummaryRow("Tarih", it) }
                SummaryRow(
                    "GPS Konumu",
                    if (metadata.gpsCoords != null) "Mevcut" else "Yok",
                )
            }
        }

        metadata.rawWarning?.let { warning ->
            Spacer(modifier = Modifier.height(12.dp))
            Text(
                text = warning,
                style = MaterialTheme.typography.bodySmall,
                color = ExifAmber,
            )
        }

        Spacer(modifier = Modifier.height(24.dp))
        OutlinedButton(
            onClick = onPickPhoto,
            shape = RoundedCornerShape(10.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(text = "Yeni Fotoğraf Seç")
        }
    }
}

@Composable
private fun SummaryRow(label: String, value: String) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = ExifMuted,
        )
        Text(
            text = value,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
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
