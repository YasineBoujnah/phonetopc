package com.lanlink.lanlink

import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream

class MainActivity : FlutterActivity() {
    private val channelName = "com.lanlink.lanlink/files"

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, channelName)
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "saveToPublicDownloads" -> {
                        val sourcePath = call.argument<String>("sourcePath")
                        val fileName = call.argument<String>("fileName")
                        val mimeType = call.argument<String>("mimeType")
                        if (sourcePath.isNullOrBlank() || fileName.isNullOrBlank()) {
                            result.error("INVALID_ARGS", "sourcePath and fileName are required", null)
                            return@setMethodCallHandler
                        }
                        try {
                            val saved = saveToPublicDownloads(sourcePath, fileName, mimeType)
                            result.success(saved)
                        } catch (e: Exception) {
                            result.error("SAVE_FAILED", e.message ?: e.toString(), null)
                        }
                    }
                    "openFile" -> {
                        val pathOrUri = call.argument<String>("pathOrUri")
                        val mimeType = call.argument<String>("mimeType")
                        if (pathOrUri.isNullOrBlank()) {
                            result.error("INVALID_ARGS", "pathOrUri is required", null)
                            return@setMethodCallHandler
                        }
                        try {
                            openFile(pathOrUri, mimeType)
                            result.success(true)
                        } catch (e: ActivityNotFoundException) {
                            result.error("NO_APP", "No app found to open this file type", null)
                        } catch (e: Exception) {
                            result.error("OPEN_FAILED", e.message ?: e.toString(), null)
                        }
                    }
                    else -> result.notImplemented()
                }
            }
    }

    private fun resolveMimeType(fileNameOrPath: String, explicitMime: String?): String {
        if (!explicitMime.isNullOrBlank() && explicitMime != "application/octet-stream") {
            return explicitMime
        }
        val ext = fileNameOrPath.substringAfterLast('.', "").lowercase()
        if (ext.isNotEmpty()) {
            val guessed = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)
            if (!guessed.isNullOrBlank()) return guessed
        }
        return "*/*"
    }

    private fun saveToPublicDownloads(sourcePath: String, fileName: String, mimeType: String?): String {
        val src = File(sourcePath)
        if (!src.exists()) {
            throw IllegalStateException("Source file not found: $sourcePath")
        }
        val safeName = fileName.replace(Regex("[/\\\\]"), "_")
        val resolvedMime = resolveMimeType(safeName, mimeType).let {
            if (it == "*/*") "application/octet-stream" else it
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, safeName)
                put(MediaStore.Downloads.MIME_TYPE, resolvedMime)
                put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/LANLink")
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val resolver = applicationContext.contentResolver
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                ?: throw IllegalStateException("Failed to create MediaStore Downloads entry")
            try {
                resolver.openOutputStream(uri)?.use { out ->
                    FileInputStream(src).use { input ->
                        input.copyTo(out)
                    }
                } ?: throw IllegalStateException("Failed to open output stream for Downloads")
                val doneValues = ContentValues().apply {
                    put(MediaStore.Downloads.IS_PENDING, 0)
                }
                resolver.update(uri, doneValues, null, null)
                return uri.toString()
            } catch (e: Exception) {
                resolver.delete(uri, null, null)
                throw e
            }
        } else {
            @Suppress("DEPRECATION")
            val publicDownloads = File(
                Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
                "LANLink"
            )
            if (!publicDownloads.exists()) {
                publicDownloads.mkdirs()
            }
            val dest = File(publicDownloads, safeName)
            FileInputStream(src).use { input ->
                FileOutputStream(dest).use { out ->
                    input.copyTo(out)
                }
            }
            return dest.absolutePath
        }
    }

    private fun openFile(pathOrUri: String, mimeType: String?) {
        val uri: Uri = if (pathOrUri.startsWith("content://")) {
            Uri.parse(pathOrUri)
        } else {
            val file = File(pathOrUri)
            if (!file.exists()) {
                throw IllegalStateException("File not found: $pathOrUri")
            }
            FileProvider.getUriForFile(this, "${applicationContext.packageName}.fileprovider", file)
        }

        val resolvedMime = when {
            !mimeType.isNullOrBlank() && mimeType != "application/octet-stream" -> mimeType
            pathOrUri.startsWith("content://") ->
                applicationContext.contentResolver.getType(uri) ?: resolveMimeType(pathOrUri, mimeType)
            else -> resolveMimeType(pathOrUri, mimeType)
        }

        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, resolvedMime)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        startActivity(intent)
    }
}
