package com.shiin.exifcleaner

import org.json.JSONObject

enum class StripMode(val wireValue: String, val label: String) {
    ALL("all", "Tümünü Sil"),
    GPS_ONLY("gps_only", "Sadece GPS"),
    KEEP_CAMERA_AND_DATE("keep_camera_and_date", "Kamera & Tarih"),
}

enum class OutputFormat(val wireValue: String, val label: String, val mimeType: String?, val ext: String?) {
    KEEP("keep", "Aynı", null, null),
    JPEG("jpeg", "JPEG", "image/jpeg", "jpg"),
    PNG("png", "PNG", "image/png", "png"),
    WEBP("web_p", "WebP (kayıpsız)", "image/webp", "webp"),
}

enum class ResizeModeKind(val label: String) {
    NONE("Yok"),
    MAX_LONG_EDGE("Uzun Kenar"),
    PERCENT("Yüzde"),
}

enum class CropAspect(val wireValue: String, val label: String) {
    ORIGINAL("original", "Orijinal"),
    SQUARE_1X1("square1x1", "1:1"),
    PORTRAIT_4X5("portrait4x5", "4:5"),
    LANDSCAPE_16X9("landscape16x9", "16:9"),
    STANDARD_4X3("standard4x3", "4:3"),
    CLASSIC_3X2("classic3x2", "3:2"),
}

enum class Rotation(val wireValue: String) {
    DEG_0("deg0"),
    DEG_90("deg90"),
    DEG_180("deg180"),
    DEG_270("deg270");

    fun rotateLeft(): Rotation = when (this) {
        DEG_0 -> DEG_270
        DEG_90 -> DEG_0
        DEG_180 -> DEG_90
        DEG_270 -> DEG_180
    }

    fun rotateRight(): Rotation = when (this) {
        DEG_0 -> DEG_90
        DEG_90 -> DEG_180
        DEG_180 -> DEG_270
        DEG_270 -> DEG_0
    }
}

data class AiEnhanceOptions(
    val enabled: Boolean = false,
    val modelId: String? = "clear_reality_v1_4x",
    val tileSize: Int = 256,
    val scaleFactor: Int = 4,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("enabled", enabled)
        .put("model_id", modelId ?: JSONObject.NULL)
        .put("tile_size", tileSize)
        .put("scale_factor", scaleFactor)
}

data class ImageTransformOptions(
    val outputFormat: OutputFormat = OutputFormat.KEEP,
    val jpegQuality: Int = 85,
    val targetSizeKb: Int? = null,
    val resizeKind: ResizeModeKind = ResizeModeKind.NONE,
    val maxLongEdgePx: Int = 2048,
    val resizePercent: Int = 50,
    val brightness: Float = 0f,
    val contrast: Float = 0f,
    val saturation: Float = 0f,
    val sharpen: Float = 0f,
    val rotation: Rotation = Rotation.DEG_0,
    val flipHorizontal: Boolean = false,
    val flipVertical: Boolean = false,
    val cropAspect: CropAspect = CropAspect.ORIGINAL,
    val ai: AiEnhanceOptions = AiEnhanceOptions(),
) {
    fun isActive(): Boolean {
        return outputFormat != OutputFormat.KEEP ||
            targetSizeKb != null ||
            resizeKind != ResizeModeKind.NONE ||
            brightness != 0f ||
            contrast != 0f ||
            saturation != 0f ||
            sharpen != 0f ||
            rotation != Rotation.DEG_0 ||
            flipHorizontal ||
            flipVertical ||
            cropAspect != CropAspect.ORIGINAL ||
            ai.enabled
    }

    fun toJson(): JSONObject {
        val resizeObj = JSONObject().apply {
            when (resizeKind) {
                ResizeModeKind.NONE -> put("mode", "none")
                ResizeModeKind.MAX_LONG_EDGE -> {
                    put("mode", "max_long_edge")
                    put("max_px", maxLongEdgePx.coerceAtLeast(1))
                }
                ResizeModeKind.PERCENT -> {
                    put("mode", "percent")
                    put("percent", resizePercent.coerceIn(1, 400).toDouble())
                }
            }
        }
        val adjObj = JSONObject()
            .put("brightness", brightness.toDouble())
            .put("contrast", contrast.toDouble())
            .put("saturation", saturation.toDouble())
            .put("sharpen", sharpen.toDouble())
            .put("rotation", rotation.wireValue)
            .put("flip_horizontal", flipHorizontal)
            .put("flip_vertical", flipVertical)
            .put("crop_aspect", cropAspect.wireValue)

        return JSONObject()
            .put("output_format", outputFormat.wireValue)
            .put("jpeg_quality", jpegQuality.coerceIn(15, 100))
            .put("target_size_kb", targetSizeKb ?: JSONObject.NULL)
            .put("resize", resizeObj)
            .put("adjustments", adjObj)
            .put("ai", ai.toJson())
    }
}

data class ProcessReport(
    val originalSizeBytes: Long,
    val outputSizeBytes: Long,
    val savedBytes: Long,
    val savedPercent: Double,
    val durationMs: Long,
    val removedMetadata: Boolean,
    val targetSizeMissed: Boolean = false,
    val outputWidth: Int? = null,
    val outputHeight: Int? = null,
    val usedLosslessPath: Boolean = true,
    val warning: String? = null,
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

    external fun renderPreviewBytes(
        bytes: ByteArray,
        fileName: String,
        optionsJson: String,
        maxEdgePx: Int,
        afterOut: Array<ByteArray?>,
    ): ByteArray

    external fun isAiSupported(): Boolean

    external fun getAiCatalogJson(): String

    external fun processImageFile(
        inputPath: String,
        outputPath: String,
        optionsJson: String,
    ): String

    fun buildOptionsJson(
        stripMode: StripMode,
        imageOps: ImageTransformOptions = ImageTransformOptions(),
    ): String {
        return JSONObject()
            .put("strip_mode", stripMode.wireValue)
            .put("image_ops", imageOps.toJson())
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
                targetSizeMissed = data.optBoolean("target_size_missed", false),
                outputWidth = if (data.has("output_width") && !data.isNull("output_width")) {
                    data.optInt("output_width")
                } else {
                    null
                },
                outputHeight = if (data.has("output_height") && !data.isNull("output_height")) {
                    data.optInt("output_height")
                } else {
                    null
                },
                usedLosslessPath = data.optBoolean("used_lossless_path", true),
                warning = data.optNullableString("warning"),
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
