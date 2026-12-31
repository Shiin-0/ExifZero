package com.shiin.exifcleaner.ui

import android.graphics.Bitmap
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import com.shiin.exifcleaner.CropAspect
import com.shiin.exifcleaner.GpsCoords
import com.shiin.exifcleaner.ImageTransformOptions
import com.shiin.exifcleaner.OutputFormat
import com.shiin.exifcleaner.PhotoMetadata
import com.shiin.exifcleaner.ProcessReport
import com.shiin.exifcleaner.ResizeModeKind
import com.shiin.exifcleaner.StripMode
import java.util.Locale
import kotlin.math.roundToInt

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
        val imageOptions: ImageTransformOptions = ImageTransformOptions(),
        val beforePreview: Bitmap? = null,
        val afterPreview: Bitmap? = null,
        val saveStatus: SaveStatus = SaveStatus.Idle,
    ) : UiState()
    data class Error(val message: String) : UiState()
}

@Composable
fun MainScreen(
    uiState: UiState,
    onPickPhoto: () -> Unit,
    onSelectStripMode: (StripMode) -> Unit,
    onUpdateImageOptions: (ImageTransformOptions) -> Unit,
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
                .padding(horizontal = 16.dp, vertical = 12.dp),
            contentAlignment = Alignment.Center,
        ) {
            when (uiState) {
                is UiState.Empty -> EmptyContent(onPickPhoto = onPickPhoto)
                is UiState.Loading -> LoadingContent()
                is UiState.Loaded -> LoadedContent(
                    state = uiState,
                    onPickPhoto = onPickPhoto,
                    onSelectStripMode = onSelectStripMode,
                    onUpdateImageOptions = onUpdateImageOptions,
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
    onUpdateImageOptions: (ImageTransformOptions) -> Unit,
    onCleanAndSave: () -> Unit,
    onRetryWithAll: () -> Unit,
) {
    val metadata = state.metadata
    val isSaving = state.saveStatus is SaveStatus.Saving
    var selectedTab by remember { mutableIntStateOf(0) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Card(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(12.dp),
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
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

        if (state.canStrip && state.beforePreview != null && state.afterPreview != null) {
            BeforeAfterPreview(
                before = state.beforePreview,
                after = state.afterPreview,
            )
        }

        if (state.canStrip) {
            TabRow(
                selectedTabIndex = selectedTab,
                containerColor = MaterialTheme.colorScheme.surface,
            ) {
                listOf("Gizlilik", "Boyut & Format", "Ayarlar", "AI").forEachIndexed { idx, title ->
                    Tab(
                        selected = selectedTab == idx,
                        onClick = { selectedTab = idx },
                        text = {
                            Text(
                                text = title,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                    )
                }
            }
        }

        when {
            !state.canStrip || selectedTab == 0 -> PrivacyTabContent(
                metadata = metadata,
                canStrip = state.canStrip,
                selectedStripMode = state.selectedStripMode,
                isSaving = isSaving,
                onSelectStripMode = onSelectStripMode,
            )
            selectedTab == 1 -> SizeFormatTabContent(
                options = state.imageOptions,
                isSaving = isSaving,
                onUpdate = onUpdateImageOptions,
            )
            selectedTab == 2 -> AdjustmentsTabContent(
                options = state.imageOptions,
                isSaving = isSaving,
                onUpdate = onUpdateImageOptions,
            )
            else -> AiTabContent(
                options = state.imageOptions,
                isSaving = isSaving,
                onUpdate = onUpdateImageOptions,
            )
        }

        when (val saveStatus = state.saveStatus) {
            is SaveStatus.Success -> {
                val reportText = saveStatus.report?.let { report ->
                    val pct = String.format(Locale.US, "%.1f", report.savedPercent.coerceAtLeast(0.0))
                    val dims = if (report.outputWidth != null && report.outputHeight != null) {
                        " · ${report.outputWidth}×${report.outputHeight}"
                    } else {
                        ""
                    }
                    val warn = report.warning?.let { "\n⚠ $it" } ?: ""
                    "\n${formatFileSize(report.originalSizeBytes)} → ${formatFileSize(report.outputSizeBytes)} · %$pct$dims · ${report.durationMs} ms$warn"
                } ?: ""
                WarningBanner(
                    text = saveStatus.message + reportText,
                    backgroundColor = if (saveStatus.report?.targetSizeMissed == true) GpsBannerBackground else SuccessBannerBackground,
                    borderColor = (if (saveStatus.report?.targetSizeMissed == true) ExifAmber else ExifGreen).copy(alpha = 0.6f),
                    textColor = if (saveStatus.report?.targetSizeMissed == true) ExifAmber else ExifGreen,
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
                Text(text = "İşleniyor ve kaydediliyor...")
            } else {
                Text(text = if (state.imageOptions.isActive()) "Uygula ve Kaydet" else "Kayıpsız Temizle ve Kaydet")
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
private fun BeforeAfterPreview(before: Bitmap, after: Bitmap) {
    var splitFraction by remember { mutableFloatStateOf(0.5f) }
    var boxWidthPx by remember { mutableFloatStateOf(1f) }
    val aspect = (after.width.toFloat() / after.height.coerceAtLeast(1).toFloat()).coerceIn(0.6f, 2.2f)

    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(aspect)
                .clip(RoundedCornerShape(10.dp))
                .background(Color(0xFF14161A))
                .onSizeChanged { size -> boxWidthPx = size.width.coerceAtLeast(1).toFloat() }
                .pointerInput(Unit) {
                    detectHorizontalDragGestures { change, dragAmount ->
                        change.consume()
                        splitFraction = (splitFraction + dragAmount / boxWidthPx).coerceIn(0f, 1f)
                    }
                },
        ) {
            Image(
                bitmap = after.asImageBitmap(),
                contentDescription = "Sonra",
                contentScale = ContentScale.Fit,
                modifier = Modifier.fillMaxSize(),
            )
            Image(
                bitmap = before.asImageBitmap(),
                contentDescription = "Önce",
                contentScale = ContentScale.Fit,
                modifier = Modifier
                    .fillMaxSize()
                    .drawWithContent {
                        clipRect(right = size.width * splitFraction) {
                            this@drawWithContent.drawContent()
                        }
                    },
            )
            Box(
                modifier = Modifier
                    .fillMaxHeight()
                    .width(2.dp)
                    .offset { IntOffset((boxWidthPx * splitFraction).roundToInt(), 0) }
                    .background(MaterialTheme.colorScheme.primary),
            )
        }
        Text(
            text = "Önce ◀ sürükleyin ▶ Sonra (önizleme maks 960px)",
            style = MaterialTheme.typography.bodySmall,
            color = ExifMuted,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
private fun PrivacyTabContent(
    metadata: PhotoMetadata,
    canStrip: Boolean,
    selectedStripMode: StripMode,
    isSaving: Boolean,
    onSelectStripMode: (StripMode) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (canStrip) {
            Card(
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(12.dp),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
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
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        StripMode.entries.forEach { mode ->
                            FilterChip(
                                selected = selectedStripMode == mode,
                                onClick = { onSelectStripMode(mode) },
                                enabled = !isSaving,
                                label = { Text(text = mode.label, maxLines = 1) },
                            )
                        }
                    }
                }
            }
        }

        metadata.gpsCoords?.let { coords ->
            GpsWarningCard(coords = coords)
        }

        if (metadata.isRaw) {
            WarningBanner(
                text = "RAW formatı — salt okunur görüntüleme, temizleme desteklenmiyor.",
                backgroundColor = RawBannerBackground,
                borderColor = ExifMuted.copy(alpha = 0.5f),
                textColor = ExifAmber,
            )
        }

        Card(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(12.dp),
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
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
    }
}

@Composable
private fun SizeFormatTabContent(
    options: ImageTransformOptions,
    isSaving: Boolean,
    onUpdate: (ImageTransformOptions) -> Unit,
) {
    var targetKbText by remember(options.targetSizeKb) {
        mutableStateOf(options.targetSizeKb?.toString() ?: "")
    }
    var maxEdgeText by remember(options.maxLongEdgePx) {
        mutableStateOf(options.maxLongEdgePx.toString())
    }
    var percentText by remember(options.resizePercent) {
        mutableStateOf(options.resizePercent.toString())
    }

    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(text = "Çıktı Formatı", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutputFormat.entries.forEach { fmt ->
                    FilterChip(
                        selected = options.outputFormat == fmt,
                        onClick = { onUpdate(options.copy(outputFormat = fmt)) },
                        enabled = !isSaving,
                        label = { Text(fmt.label) },
                    )
                }
            }

            if (options.outputFormat == OutputFormat.JPEG || options.outputFormat == OutputFormat.KEEP) {
                Text(text = "JPEG Kalitesi: ${options.jpegQuality}", style = MaterialTheme.typography.bodySmall)
                Slider(
                    value = options.jpegQuality.toFloat(),
                    onValueChange = { onUpdate(options.copy(jpegQuality = it.roundToInt().coerceIn(15, 100))) },
                    valueRange = 15f..100f,
                    enabled = !isSaving,
                )
                OutlinedTextField(
                    value = targetKbText,
                    onValueChange = { raw ->
                        targetKbText = raw.filter { it.isDigit() }
                        val parsed = targetKbText.toIntOrNull()?.takeIf { it > 0 }
                        onUpdate(options.copy(targetSizeKb = parsed))
                    },
                    label = { Text("Hedef KB (opsiyonel)") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    enabled = !isSaving,
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                Text(
                    text = "Kalite ve hedef KB yalnızca JPEG için geçerlidir (PNG/WebP kayıpsızdır).",
                    style = MaterialTheme.typography.bodySmall,
                    color = ExifMuted,
                )
            }

            HorizontalDivider(color = ExifSurfaceVariant)
            Text(text = "Yeniden Boyutlandırma", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ResizeModeKind.entries.forEach { kind ->
                    FilterChip(
                        selected = options.resizeKind == kind,
                        onClick = { onUpdate(options.copy(resizeKind = kind)) },
                        enabled = !isSaving,
                        label = { Text(kind.label) },
                    )
                }
            }

            when (options.resizeKind) {
                ResizeModeKind.NONE -> Unit
                ResizeModeKind.MAX_LONG_EDGE -> OutlinedTextField(
                    value = maxEdgeText,
                    onValueChange = { raw ->
                        maxEdgeText = raw.filter { it.isDigit() }
                        val v = maxEdgeText.toIntOrNull()?.takeIf { it > 0 }
                        if (v != null) onUpdate(options.copy(maxLongEdgePx = v))
                    },
                    label = { Text("Maksimum Uzun Kenar (px)") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    enabled = !isSaving,
                    modifier = Modifier.fillMaxWidth(),
                )
                ResizeModeKind.PERCENT -> OutlinedTextField(
                    value = percentText,
                    onValueChange = { raw ->
                        percentText = raw.filter { it.isDigit() }
                        val v = percentText.toIntOrNull()?.coerceIn(1, 400)
                        if (v != null) onUpdate(options.copy(resizePercent = v))
                    },
                    label = { Text("Yüzde (%)") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    enabled = !isSaving,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}

@Composable
private fun AdjustmentsTabContent(
    options: ImageTransformOptions,
    isSaving: Boolean,
    onUpdate: (ImageTransformOptions) -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(text = "Parlaklık: ${options.brightness.roundToInt()}", style = MaterialTheme.typography.bodySmall)
            Slider(
                value = options.brightness,
                onValueChange = { onUpdate(options.copy(brightness = it)) },
                valueRange = -100f..100f,
                enabled = !isSaving,
            )
            Text(text = "Kontrast: ${options.contrast.roundToInt()}", style = MaterialTheme.typography.bodySmall)
            Slider(
                value = options.contrast,
                onValueChange = { onUpdate(options.copy(contrast = it)) },
                valueRange = -100f..100f,
                enabled = !isSaving,
            )
            Text(text = "Doygunluk: ${options.saturation.roundToInt()}", style = MaterialTheme.typography.bodySmall)
            Slider(
                value = options.saturation,
                onValueChange = { onUpdate(options.copy(saturation = it)) },
                valueRange = -100f..100f,
                enabled = !isSaving,
            )
            Text(text = "Keskinlik: ${options.sharpen.roundToInt()}", style = MaterialTheme.typography.bodySmall)
            Slider(
                value = options.sharpen,
                onValueChange = { onUpdate(options.copy(sharpen = it)) },
                valueRange = 0f..100f,
                enabled = !isSaving,
            )

            HorizontalDivider(color = ExifSurfaceVariant)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = { onUpdate(options.copy(rotation = options.rotation.rotateLeft())) },
                    enabled = !isSaving,
                ) { Text("⟲ 90° Sol") }
                OutlinedButton(
                    onClick = { onUpdate(options.copy(rotation = options.rotation.rotateRight())) },
                    enabled = !isSaving,
                ) { Text("⟳ 90° Sağ") }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(
                    checked = options.flipHorizontal,
                    onCheckedChange = { onUpdate(options.copy(flipHorizontal = it)) },
                    enabled = !isSaving,
                )
                Text("Yatay", style = MaterialTheme.typography.bodySmall)
                Spacer(modifier = Modifier.width(12.dp))
                Checkbox(
                    checked = options.flipVertical,
                    onCheckedChange = { onUpdate(options.copy(flipVertical = it)) },
                    enabled = !isSaving,
                )
                Text("Dikey", style = MaterialTheme.typography.bodySmall)
            }

            Text(text = "Kırpma", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                CropAspect.entries.forEach { aspect ->
                    FilterChip(
                        selected = options.cropAspect == aspect,
                        onClick = { onUpdate(options.copy(cropAspect = aspect)) },
                        enabled = !isSaving,
                        label = { Text(aspect.label) },
                    )
                }
            }

            OutlinedButton(
                onClick = {
                    onUpdate(
                        options.copy(
                            brightness = 0f,
                            contrast = 0f,
                            saturation = 0f,
                            sharpen = 0f,
                            rotation = com.shiin.exifcleaner.Rotation.DEG_0,
                            flipHorizontal = false,
                            flipVertical = false,
                            cropAspect = CropAspect.ORIGINAL,
                        ),
                    )
                },
                enabled = !isSaving,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text("Ayarları Sıfırla")
            }
        }
    }
}

@Composable
private fun AiTabContent(
    options: ImageTransformOptions,
    isSaving: Boolean,
    onUpdate: (ImageTransformOptions) -> Unit,
) {
    val aiSupported = remember {
        try {
            com.shiin.exifcleaner.NativeBridge.isAiSupported()
        } catch (_: Throwable) {
            false
        }
    }

    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (!aiSupported) {
                WarningBanner(
                    text = "Bu APK ultra hafif Standart sürümdür (ONNX Runtime dahil değil). AI çıkarımı için AI Edition (--features ai) APK derlemesini kullanın.",
                    backgroundColor = RawBannerBackground,
                    borderColor = ExifMuted.copy(alpha = 0.5f),
                    textColor = ExifAmber,
                )
            } else {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = "AI İyileştirmeyi Etkinleştir",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Checkbox(
                        checked = options.ai.enabled,
                        onCheckedChange = { enabled ->
                            onUpdate(options.copy(ai = options.ai.copy(enabled = enabled)))
                        },
                        enabled = !isSaving,
                    )
                }

                Text(text = "Karo (Tile) Boyutu", style = MaterialTheme.typography.bodySmall, color = ExifMuted)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(256, 512).forEach { size ->
                        FilterChip(
                            selected = options.ai.tileSize == size,
                            onClick = { onUpdate(options.copy(ai = options.ai.copy(tileSize = size))) },
                            enabled = !isSaving,
                            label = { Text("${size}px") },
                        )
                    }
                }

                Text(text = "Ölçek", style = MaterialTheme.typography.bodySmall, color = ExifMuted)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(1, 4).forEach { scale ->
                        FilterChip(
                            selected = options.ai.scaleFactor == scale,
                            onClick = { onUpdate(options.copy(ai = options.ai.copy(scaleFactor = scale))) },
                            enabled = !isSaving,
                            label = { Text("${scale}×") },
                        )
                    }
                }

                Text(
                    text = "Güvenli maksimum çıktı sınırı: 36 MP (OOM koruması).",
                    style = MaterialTheme.typography.bodySmall,
                    color = ExifMuted,
                )
            }

            HorizontalDivider(color = ExifSurfaceVariant)
            Text(
                text = "Önerilen Hafif Modeller (ONNX)",
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.primary,
            )
            DetailRow(label = "4x ClearReality V1", value = "~1.7 MB · Upscale")
            DetailRow(label = "Zero-DCE++", value = "<2 MB · Düşük Işık")
            DetailRow(label = "RealESR-General x4v3", value = "~4.9 MB · Denoise")
            DetailRow(label = "4x PurePhoto RealPLKSR", value = "~29.9 MB · HQ")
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
