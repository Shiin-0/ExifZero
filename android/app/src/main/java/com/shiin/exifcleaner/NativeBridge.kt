package com.shiin.exifcleaner

import org.json.JSONObject

enum class StripMode(val wireValue: String, val label: String) {
    ALL("all", "Tümünü Sil"),
    GPS_ONLY("gps_only", "Sadece GPS"),
    KEEP_CAMERA_AND_DATE("keep_camera_and_date", "Kamera & Tarih"),
}

data class ProcessReport(
    val originalSizeBytes: Long,
    val outputSizeBytes: Long,
    val savedBytes: Long,
    val savedPercent: Double,
    val durationMs: Long,
    val removedMetadata: Boolean,
)

data class GpsCoords(
    val lat: Double,
    val lon: Double,
)

data class PhotoMetadata(
    val fileName: String,
    val fileSizeBytes: Long,
    val cameraMake: String?,
    val cameraModel: String?,
    val lensModel: String?,
    val iso: String?,
    val shutterSpeed: String?,
    val aperture: String?,
    val focalLength: String?,
    val dateTaken: String?,
    val gpsCoords: GpsCoords?,
    val isRaw: Boolean,
    val hasExif: Boolean,
    val rawWarning: String?,
)

sealed class MetadataResponse {
    data class Success(val data: PhotoMetadata) : MetadataResponse()
    data class Failure(val error: String) : MetadataResponse()
}

object NativeBridge {
    const val XMP_GPS_ERROR_CODE = "XMP_GPS_DETECTED"

    init {
        System.loadLibrary("exif_cleaner_android")
    }

    external fun readMetadataJson(bytes: ByteArray, fileName: String): String

    external fun stripMetadataBytes(bytes: ByteArray, fileName: String): ByteArray

    external fun processImageBytes(
        bytes: ByteArray,
        fileName: String,
        optionsJson: String,
        reportOut: Array<String?>,
    ): ByteArray

    fun buildOptionsJson(stripMode: StripMode): String {
        return JSONObject()
            .put("strip_mode", stripMode.wireValue)
            .toString()
    }

    fun parseProcessReport(json: String?): ProcessReport? {
        if (json.isNullOrBlank()) return null
        return try {
            val root = JSONObject(json)
            if (!root.optBoolean("ok", false)) return null
            val data = root.optJSONObject("data") ?: return null
            ProcessReport(
                originalSizeBytes = data.optLong("original_size_bytes", 0L),
                outputSizeBytes = data.optLong("output_size_bytes", 0L),
                savedBytes = data.optLong("saved_bytes", 0L),
                savedPercent = data.optDouble("saved_percent", 0.0),
                durationMs = data.optLong("duration_ms", 0L),
                removedMetadata = data.optBoolean("removed_metadata", false),
            )
        } catch (_: Exception) {
            null
        }
    }

    fun parseMetadataResponse(json: String): MetadataResponse {
        return try {
            val root = JSONObject(json)
            if (root.optBoolean("ok", false)) {
                val dataObj = root.optJSONObject("data")
                    ?: return MetadataResponse.Failure("Eksik metadata yanıtı alındı.")
                val gpsObj = dataObj.optJSONObject("gps_coords")
                val gpsCoords = if (gpsObj != null) {
                    GpsCoords(
                        lat = gpsObj.getDouble("lat"),
                        lon = gpsObj.getDouble("lon"),
                    )
                } else {
                    null
                }

                MetadataResponse.Success(
                    PhotoMetadata(
                        fileName = dataObj.optString("file_name", ""),
                        fileSizeBytes = dataObj.optLong("file_size_bytes", 0L),
                        cameraMake = dataObj.optNullableString("camera_make"),
                        cameraModel = dataObj.optNullableString("camera_model"),
                        lensModel = dataObj.optNullableString("lens_model"),
                        iso = dataObj.optNullableString("iso"),
                        shutterSpeed = dataObj.optNullableString("shutter_speed"),
                        aperture = dataObj.optNullableString("aperture"),
                        focalLength = dataObj.optNullableString("focal_length"),
                        dateTaken = dataObj.optNullableString("date_taken"),
                        gpsCoords = gpsCoords,
                        isRaw = dataObj.optBoolean("is_raw", false),
                        hasExif = dataObj.optBoolean("has_exif", false),
                        rawWarning = dataObj.optNullableString("raw_warning"),
                    ),
                )
            } else {
                val errorMessage = root.optNullableString("error")
                    ?: "Bilinmeyen metadata okuma hatası."
                MetadataResponse.Failure(errorMessage)
            }
        } catch (err: Exception) {
            MetadataResponse.Failure("Metadata JSON ayrıştırılamadı: ${err.message ?: "bilinmeyen hata"}")
        }
    }

    private fun JSONObject.optNullableString(key: String): String? {
        if (!has(key) || isNull(key)) return null
        return optString(key).takeIf { it.isNotEmpty() }
    }
}
