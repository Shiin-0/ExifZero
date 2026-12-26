package com.shiin.exifcleaner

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
import com.shiin.exifcleaner.ui.UiState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private var uiState by mutableStateOf<UiState>(UiState.Empty)

    private val openDocumentLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            loadPhotoMetadata(uri)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        setContent {
            ExifCleanerTheme {
                MainScreen(
                    uiState = uiState,
                    onPickPhoto = { launchPhotoPicker() },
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

    private fun loadPhotoMetadata(uri: Uri) {
        uiState = UiState.Loading
        lifecycleScope.launch {
            val result = withContext(Dispatchers.IO) {
                try {
                    val fileName = queryDisplayName(uri) ?: "photo.jpg"
                    val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                        ?: return@withContext UiState.Error("Dosya akışı açılamadı.")

                    val json = NativeBridge.readMetadataJson(bytes, fileName)
                    when (val response = NativeBridge.parseMetadataResponse(json)) {
                        is MetadataResponse.Success -> UiState.Loaded(response.data)
                        is MetadataResponse.Failure -> UiState.Error(response.error)
                    }
                } catch (err: Exception) {
                    UiState.Error(err.message ?: "Dosya okunurken beklenmeyen bir hata oluştu.")
                }
            }
            uiState = result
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
}
