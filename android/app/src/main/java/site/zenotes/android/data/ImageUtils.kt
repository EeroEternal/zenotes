package site.zenotes.android.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import kotlin.math.max
import kotlin.math.roundToInt

data class PreparedImage(
    val bytes: ByteArray,
    val contentType: String
)

object ImageUtils {
    private const val MAX_DIMENSION = 2048
    private const val MAX_RAW_BYTES = 1_500_000
    private const val HARD_LIMIT_BYTES = 5_500_000 // Worker enforces 6 MB

    fun createCameraImageUri(context: Context): Uri {
        val dir = File(context.cacheDir, "camera").apply { mkdirs() }
        val file = File(dir, "capture_${System.currentTimeMillis()}.jpg")
        return FileProvider.getUriForFile(
            context,
            "${context.packageName}.fileprovider",
            file
        )
    }

    /**
     * Reads an image URI, applies EXIF rotation, and downscales/compresses large photos
     * so mobile uploads are fast and always stay under the server's 6 MB limit.
     */
    suspend fun prepareImageForUpload(context: Context, uri: Uri): PreparedImage =
        withContext(Dispatchers.IO) {
            val resolver = context.contentResolver
            val mimeType = resolver.getType(uri)?.lowercase()?.trim()

            val rawBytes = resolver.openInputStream(uri)?.use { it.readBytes() }
                ?: throw IOException("Could not read selected image")

            if (rawBytes.isEmpty()) {
                throw IOException("Selected image is empty")
            }

            // Preserve animated GIFs as-is when within limit
            if (mimeType == "image/gif" && rawBytes.size <= HARD_LIMIT_BYTES) {
                return@withContext PreparedImage(rawBytes, "image/gif")
            }

            // Read EXIF orientation
            val orientation = try {
                resolver.openInputStream(uri)?.use { input ->
                    ExifInterface(input).getAttributeInt(
                        ExifInterface.TAG_ORIENTATION,
                        ExifInterface.ORIENTATION_NORMAL
                    )
                } ?: ExifInterface.ORIENTATION_NORMAL
            } catch (_: Exception) {
                ExifInterface.ORIENTATION_NORMAL
            }

            // If small enough and doesn't need rotation, send original bytes directly
            if (rawBytes.size <= MAX_RAW_BYTES && orientation == ExifInterface.ORIENTATION_NORMAL) {
                val contentType = when {
                    mimeType != null && mimeType.startsWith("image/") -> mimeType
                    else -> "application/octet-stream"
                }
                return@withContext PreparedImage(rawBytes, contentType)
            }

            // Decode bounds first to avoid OOM on high-megapixel phone cameras
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size, bounds)
            val srcWidth = bounds.outWidth
            val srcHeight = bounds.outHeight

            if (srcWidth <= 0 || srcHeight <= 0) {
                // Fallback: let the server sniff raw bytes (e.g. formats Android BitmapFactory doesn't decode)
                if (rawBytes.size > HARD_LIMIT_BYTES) {
                    throw IOException("Image is too large (max 6 MB)")
                }
                return@withContext PreparedImage(
                    rawBytes,
                    if (mimeType != null && mimeType.startsWith("image/")) mimeType else "application/octet-stream"
                )
            }

            var inSampleSize = 1
            while (max(srcWidth / inSampleSize, srcHeight / inSampleSize) > MAX_DIMENSION * 2) {
                inSampleSize *= 2
            }

            val decodeOpts = BitmapFactory.Options().apply { this.inSampleSize = inSampleSize }
            val decoded = BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size, decodeOpts)
                ?: throw IOException("Unsupported image format")

            val oriented = applyExifOrientation(decoded, orientation)
            if (oriented !== decoded) decoded.recycle()

            val scaled = scaleDownIfNeeded(oriented, MAX_DIMENSION)
            if (scaled !== oriented) oriented.recycle()

            try {
                val keepPng = mimeType == "image/png" && scaled.hasAlpha()
                if (keepPng) {
                    val out = ByteArrayOutputStream()
                    scaled.compress(Bitmap.CompressFormat.PNG, 100, out)
                    val pngBytes = out.toByteArray()
                    if (pngBytes.size <= HARD_LIMIT_BYTES) {
                        return@withContext PreparedImage(pngBytes, "image/png")
                    }
                }

                // Compress as JPEG, stepping down quality if still above limit
                var quality = 86
                var jpegBytes: ByteArray
                do {
                    val out = ByteArrayOutputStream()
                    scaled.compress(Bitmap.CompressFormat.JPEG, quality, out)
                    jpegBytes = out.toByteArray()
                    quality -= 10
                } while (jpegBytes.size > HARD_LIMIT_BYTES && quality >= 40)

                if (jpegBytes.size > HARD_LIMIT_BYTES) {
                    throw IOException("Image is too large even after compression (max 6 MB)")
                }
                PreparedImage(jpegBytes, "image/jpeg")
            } finally {
                scaled.recycle()
            }
        }

    private fun scaleDownIfNeeded(bitmap: Bitmap, maxDim: Int): Bitmap {
        val largest = max(bitmap.width, bitmap.height)
        if (largest <= maxDim) return bitmap
        val ratio = maxDim.toFloat() / largest.toFloat()
        val targetW = max(1, (bitmap.width * ratio).roundToInt())
        val targetH = max(1, (bitmap.height * ratio).roundToInt())
        return Bitmap.createScaledBitmap(bitmap, targetW, targetH, true)
    }

    private fun applyExifOrientation(bitmap: Bitmap, orientation: Int): Bitmap {
        val matrix = Matrix()
        when (orientation) {
            ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
            ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
            ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
            ExifInterface.ORIENTATION_TRANSPOSE -> {
                matrix.postRotate(90f)
                matrix.postScale(-1f, 1f)
            }
            ExifInterface.ORIENTATION_TRANSVERSE -> {
                matrix.postRotate(270f)
                matrix.postScale(-1f, 1f)
            }
            else -> return bitmap
        }
        return Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
    }
}
