package com.shiin.exifcleaner

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.lifecycleScope
import com.shiin.exifcleaner.ui.ExifCleanerTheme
import com.shiin.exifcleaner.ui.MainScreen
import com.shiin.exifcleaner.ui.SaveStatus
import com.shiin.exifcleaner.ui.UiState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale

class MainActivity : ComponentActivity() {
    private var uiState by mutableStateOf<UiState>(UiState.Empty)
    private var currentBytes: ByteArray? = null
    private var currentFileName: String? = null
    private var pendingSuggestedName: String? = null
    private var previewJob: Job? = null

    private val openDocumentLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            loadPhotoMetadata(uri)
        }
    }

    private val createJpegLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("image/jpeg"),
    ) { uri ->
        handleSaveDestination(uri)
    }

    private val createPngLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("image/png"),
    ) { uri ->
        handleSaveDestination(uri)
    }

    private val createWebpLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("image/webp"),
    ) { uri ->
        handleSaveDestination(uri)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        setContent {
            ExifCleanerTheme {
                MainScreen(
                    uiState = uiState,
                    onPickPhoto = { launchPhotoPicker() },
                    onSelectStripMode = { mode -> updateStripMode(mode) },
                    onUpdateImageOptions = { ops -> updateImageOptions(ops) },
                    onCleanAndSave = { launchSaveDocument(null) },
                    onRetryWithAll = { launchSaveDocument(StripMode.ALL) },
                )
            }
        }
    }

    private fun updateStripMode(mode: StripMode) {
        val loaded = uiState as? UiState.Loaded ?: return
        if (loaded.saveStatus is SaveStatus.Saving) return
        uiState = loaded.copy(
            selectedStripMode = mode,
            saveStatus = SaveStatus.Idle,
        )
    }

    private fun updateImageOptions(options: ImageTransformOptions) {
        val loaded = uiState as? UiState.Loaded ?: return
        if (loaded.saveStatus is SaveStatus.Saving) return
        uiState = loaded.copy(
            imageOptions = options,
            saveStatus = SaveStatus.Idle,
        )
        schedulePreviewRefresh()
    }

    private fun schedulePreviewRefresh() {
        previewJob?.cancel()
        val loaded = uiState as? UiState.Loaded ?: return
        if (!loaded.canStrip) return
        val bytes = currentBytes ?: return
        val fileName = currentFileName ?: loaded.metadata.fileName
        val optionsJson = NativeBridge.buildOptionsJson(loaded.selectedStripMode, loaded.imageOptions)

        previewJob = lifecycleScope.launch {
            delay(120L)
            val pair = withContext(Dispatchers.Default) {
                try {
                    val afterOut = arrayOfNulls<ByteArray>(1)
                    val beforePng = NativeBridge.renderPreviewBytes(
                        bytes,
                        fileName,
                        optionsJson,
                        960,
                        afterOut,
                    )
                    val afterPng = afterOut[0] ?: beforePng
                    val beforeBmp = BitmapFactory.decodeByteArray(beforePng, 0, beforePng.size)
                    val afterBmp = BitmapFactory.decodeByteArray(afterPng, 0, afterPng.size)
                    if (beforeBmp != null && afterBmp != null) {
                        Pair<Bitmap, Bitmap>(beforeBmp, afterBmp)
                    } else {
                        null
                    }
                } catch (_: Exception) {
                    null
                }
            }
            val latest = uiState as? UiState.Loaded ?: return@launch
            if (pair != null) {
                uiState = latest.copy(
                    beforePreview = pair.first,
                    afterPreview = pair.second,
                )
            }
        }
    }

    private fun launchPhotoPicker() {
        openDocumentLauncher.launch(
            arrayOf(
                "image/*",
                "application/octet-stream",
            ),
        )
    }

    private fun launchSaveDocument(overrideMode: StripMode?) {
        val loaded = uiState as? UiState.Loaded ?: return
        if (!loaded.canStrip || loaded.saveStatus is SaveStatus.Saving) return

        if (overrideMode != null) {
            uiState = loaded.copy(selectedStripMode = overrideMode)
        }

        val fileName = loaded.metadata.fileName
        val targetExt = loaded.imageOptions.outputFormat.ext ?: fileExtension(fileName)
        val suggestedName = buildOutputFileName(fileName, targetExt)
        pendingSuggestedName = suggestedName

        when (targetExt) {
            "jpg", "jpeg" -> createJpegLauncher.launch(suggestedName)
            "png" -> createPngLauncher.launch(suggestedName)
            "webp" -> createWebpLauncher.launch(suggestedName)
        }
    }

    private fun loadPhotoMetadata(uri: Uri) {
        previewJob?.cancel()
        currentBytes = null
        currentFileName = null
        pendingSuggestedName = null
        uiState = UiState.Loading

        lifecycleScope.launch {
            val loadedPair = withContext(Dispatchers.IO) {
                try {
                    val fileName = queryDisplayName(uri) ?: "photo.jpg"
                    val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                        ?: return@withContext Pair<UiState, ByteArray?>(
                            UiState.Error("Dosya akışı açılamadı."),
                            null,
                        )

                    val json = NativeBridge.readMetadataJson(bytes, fileName)
                    when (val response = NativeBridge.parseMetadataResponse(json)) {
                        is MetadataResponse.Success -> {
                            val meta = response.data
                            val canStrip = isStrippableFormat(meta.fileName, meta.isRaw)
                            val disabledReason = when {
                                meta.isRaw -> "RAW dosyaları salt okunur olarak görüntülenir."
                                !canStrip -> "Yalnızca JPG, PNG ve WebP formatları işlenebilir."
                                else -> null
                            }
                            Pair(
                                UiState.Loaded(
                                    metadata = meta,
                                    canStrip = canStrip,
                                    stripDisabledReason = disabledReason,
                                    saveStatus = SaveStatus.Idle,
                                ),
                                bytes,
                            )
                        }
                        is MetadataResponse.Failure -> Pair(UiState.Error(response.error), null)
                    }
                } catch (err: Exception) {
                    Pair(
                        UiState.Error(err.message ?: "Dosya okunurken beklenmeyen bir hata oluştu."),
                        null,
                    )
                }
            }

            val nextState = loadedPair.first
            if (nextState is UiState.Loaded) {
                currentBytes = loadedPair.second
                currentFileName = nextState.metadata.fileName
            }
            uiState = nextState
            if (nextState is UiState.Loaded && nextState.canStrip) {
                schedulePreviewRefresh()
            }
        }
    }

    private fun handleSaveDestination(saveUri: Uri?) {
        if (saveUri == null) {
            pendingSuggestedName = null
            return
        }

        val currentLoaded = uiState as? UiState.Loaded ?: return
        val bytes = currentBytes
        val fileName = currentFileName ?: currentLoaded.metadata.fileName
        if (bytes == null) {
            uiState = currentLoaded.copy(
                saveStatus = SaveStatus.Error("Bellekteki fotoğraf verisi bulunamadı. Lütfen fotoğrafı tekrar seçin."),
            )
            return
        }

        val fallbackName = pendingSuggestedName ?: buildOutputFileName(fileName, null)
        pendingSuggestedName = null
        uiState = currentLoaded.copy(saveStatus = SaveStatus.Saving)

        val optionsJson = NativeBridge.buildOptionsJson(
            currentLoaded.selectedStripMode,
            currentLoaded.imageOptions,
        )
        val reportOut = arrayOfNulls<String>(1)

        lifecycleScope.launch {
            val status = withContext(Dispatchers.IO) {
                try {
                    val cleanedBytes = NativeBridge.processImageBytes(
                        bytes,
                        fileName,
                        optionsJson,
                        reportOut,
                    )
                    val report = NativeBridge.parseProcessReport(reportOut[0])
                    val outputStream = contentResolver.openOutputStream(saveUri)
                        ?: return@withContext SaveStatus.Error("Hedef dosya yazılamadı.")
                    outputStream.use { stream ->
                        stream.write(cleanedBytes)
                        stream.flush()
                    }
                    val savedName = queryDisplayName(saveUri) ?: fallbackName
                    SaveStatus.Success("Kaydedildi: $savedName", report = report)
                } catch (err: IllegalArgumentException) {
                    val msg = err.message ?: "Bu dosya formatı için işlem desteklenmiyor."
                    SaveStatus.Error(
                        message = msg,
                        canFallbackToAll = msg.contains(NativeBridge.XMP_GPS_ERROR_CODE),
                    )
                } catch (err: Exception) {
                    SaveStatus.Error(
                        message = err.message ?: "Dosya kaydedilirken beklenmeyen bir hata oluştu.",
                    )
                }
            }

            val latest = uiState as? UiState.Loaded ?: return@launch
            uiState = latest.copy(saveStatus = status)
        }
    }

    private fun queryDisplayName(uri: Uri): String? {
        return contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            val nameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (nameIndex >= 0 && cursor.moveToFirst()) {
                cursor.getString(nameIndex)
            } else {
                null
            }
        }
    }

    private fun fileExtension(fileName: String): String {
        val dotIndex = fileName.lastIndexOf('.')
        if (dotIndex <= 0 || dotIndex == fileName.lastIndex) return ""
        return fileName.substring(dotIndex + 1).lowercase(Locale.ROOT)
    }

    private fun isStrippableFormat(fileName: String, isRaw: Boolean): Boolean {
        if (isRaw) return false
        return fileExtension(fileName) in STRIPPABLE_EXTENSIONS
    }

    private fun buildOutputFileName(fileName: String, extOverride: String?): String {
        val dotIndex = fileName.lastIndexOf('.')
        val base = if (dotIndex > 0 && dotIndex < fileName.lastIndex) {
            fileName.substring(0, dotIndex)
        } else {
            fileName
        }
        val ext = extOverride ?: fileExtension(fileName).ifBlank { null }
        return if (ext != null) "${base}_clean.$ext" else "${base}_clean"
    }

    companion object {
        private val STRIPPABLE_EXTENSIONS = setOf("jpg", "jpeg", "png", "webp")
    }
}
