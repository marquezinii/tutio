package app.tutio.android

import android.app.Activity
import android.content.ContentValues
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.annotation.RequiresApi
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class SaveDownloadArgs {
  lateinit var path: String
  lateinit var name: String
  var mime: String = "application/octet-stream"
}

/**
 * Puts a file Tutio made (a backup) in the phone's shared Downloads, where the Files app shows
 * it and where it outlives the app. Through MediaStore, which needs no storage permission on
 * Android 10+; older versions get an error and Rust keeps the file in the app's own folder.
 */
@TauriPlugin
class FilesPlugin(private val activity: Activity) : Plugin(activity) {

  /** `path`: the file Rust wrote. Answers `name`, the file's name in Downloads. */
  @Command
  fun saveDownload(invoke: Invoke) {
    val args = invoke.parseArgs(SaveDownloadArgs::class.java)
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
      invoke.reject("unsupported")
      return
    }
    // Off the main thread: a backup can be a few megabytes.
    Thread {
      try {
        val result = JSObject()
        result.put("name", save(args))
        invoke.resolve(result)
      } catch (e: Exception) {
        invoke.reject(e.message ?: "save_failed")
      }
    }.start()
  }

  @RequiresApi(Build.VERSION_CODES.Q)
  private fun save(args: SaveDownloadArgs): String {
    val resolver = activity.applicationContext.contentResolver
    val values = ContentValues().apply {
      put(MediaStore.Downloads.DISPLAY_NAME, args.name)
      put(MediaStore.Downloads.MIME_TYPE, args.mime)
      put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
      // Hidden from other apps until it is complete.
      put(MediaStore.Downloads.IS_PENDING, 1)
    }
    val collection = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
    val uri = resolver.insert(collection, values) ?: throw IllegalStateException("insert_failed")
    try {
      resolver.openOutputStream(uri)?.use { out ->
        File(args.path).inputStream().use { it.copyTo(out) }
      } ?: throw IllegalStateException("open_failed")
      resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
    } catch (e: Exception) {
      resolver.delete(uri, null, null)
      throw e
    }
    // Android renames the file when Downloads already has one by that name.
    resolver.query(uri, arrayOf(MediaStore.Downloads.DISPLAY_NAME), null, null, null)?.use {
      if (it.moveToFirst()) return it.getString(0)
    }
    return args.name
  }
}
