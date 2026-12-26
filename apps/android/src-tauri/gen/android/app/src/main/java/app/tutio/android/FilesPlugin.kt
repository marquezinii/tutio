package app.tutio.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.activity.result.ActivityResult
import androidx.annotation.RequiresApi
import app.tauri.annotation.ActivityCallback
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
 * Puts a file Tutio made (a backup) where the Files app shows it and where it outlives the app:
 * the phone's shared Downloads, through MediaStore, which needs no storage permission on
 * Android 10+. On older versions the system asks the person where to keep it.
 */
@TauriPlugin
class FilesPlugin(private val activity: Activity) : Plugin(activity) {

  /**
   * `path`: the file Rust wrote, there until this answers. Answers `place`, where the person
   * finds it. Its errors start with a code the interface has a sentence for.
   */
  @Command
  fun saveDownload(invoke: Invoke) {
    val args = invoke.parseArgs(SaveDownloadArgs::class.java)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      answer(invoke) { "Downloads/${save(args)}" }
      return
    }
    val where = Intent(Intent.ACTION_CREATE_DOCUMENT)
      .addCategory(Intent.CATEGORY_OPENABLE)
      .setType(args.mime)
      .putExtra(Intent.EXTRA_TITLE, args.name)
    try {
      startActivityForResult(invoke, where, "placeChosen")
    } catch (e: ActivityNotFoundException) {
      invoke.reject("storage_failed: ${e.message}")
    }
  }

  @ActivityCallback
  fun placeChosen(invoke: Invoke, result: ActivityResult) {
    val document = result.data?.data
    if (result.resultCode != Activity.RESULT_OK || document == null) {
      invoke.reject("backup_cancelled")
      return
    }
    val args = invoke.parseArgs(SaveDownloadArgs::class.java)
    answer(invoke) {
      try {
        write(args, document)
      } catch (e: Exception) {
        // An empty file by that name would pass for the backup.
        runCatching { DocumentsContract.deleteDocument(activity.contentResolver, document) }
        throw e
      }
      nameOf(document) ?: args.name
    }
  }

  /** Off the main thread: a backup can be a few megabytes. */
  private fun answer(invoke: Invoke, save: () -> String) {
    Thread {
      try {
        invoke.resolve(JSObject().apply { put("place", save()) })
      } catch (e: Exception) {
        invoke.reject("storage_failed: ${e.message}")
      }
    }.start()
  }

  private fun write(args: SaveDownloadArgs, to: Uri) {
    // Truncated: the person may have chosen to replace a longer file.
    val out = activity.contentResolver.openOutputStream(to, "wt") ?: throw IllegalStateException("open failed")
    out.use { File(args.path).inputStream().use { file -> file.copyTo(it) } }
  }

  /** The name a file ended up with: Android renames one when its folder has another by it. */
  private fun nameOf(file: Uri): String? =
    activity.contentResolver.query(file, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
      if (it.moveToFirst()) it.getString(0) else null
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
    val uri = resolver.insert(collection, values) ?: throw IllegalStateException("insert failed")
    try {
      write(args, uri)
      resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
    } catch (e: Exception) {
      resolver.delete(uri, null, null)
      throw e
    }
    return nameOf(uri) ?: args.name
  }
}
