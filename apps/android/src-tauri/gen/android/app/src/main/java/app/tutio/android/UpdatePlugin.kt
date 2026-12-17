package app.tutio.android

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import android.webkit.WebView
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean

@InvokeArg
class StageArgs {
  lateinit var path: String
  var versionCode: Long = 0
}

/**
 * Installs Tutio's own updates without asking. Rust downloads the APK and checks its SHA-256
 * (`stage`); this hands it to the system's PackageInstaller the next time Tutio goes to the
 * background with nothing playing. Android installs it with no window and no tap when Tutio
 * updates itself on Android 12+ and may install apps (the "install unknown apps" switch);
 * it also checks the APK is signed like the installed app, so only our builds get in.
 * Anything that would need a tap waits for the person in Settings instead.
 */
@TauriPlugin
class UpdatePlugin(private val activity: Activity) : Plugin(activity) {
  private val context: Context get() = activity.applicationContext

  override fun load(webView: WebView) {
    // The whole app went to the background (all activities stopped): the quiet moment.
    Handler(Looper.getMainLooper()).post {
      ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
        override fun onStop(owner: LifecycleOwner) = Updates.installQuietly(context)
      })
    }
  }

  @Command
  fun stage(invoke: Invoke) {
    val args = invoke.parseArgs(StageArgs::class.java)
    Updates.stage(context, args.path, args.versionCode)
    invoke.resolve()
  }

  @Command
  fun clear(invoke: Invoke) {
    Updates.clear(context)
    invoke.resolve()
  }

  /** `blocked`: what keeps the staged update from installing by itself, if anything. */
  @Command
  fun state(invoke: Invoke) {
    val result = JSObject()
    Updates.blocked(context)?.let { result.put("blocked", it) }
    invoke.resolve(result)
  }

  @Command
  fun network(invoke: Invoke) {
    val cm = context.getSystemService(ConnectivityManager::class.java)
    val result = JSObject()
    result.put("metered", cm?.isActiveNetworkMetered ?: true)
    invoke.resolve(result)
  }

  /** Android 8+: the per-app switch that lets Tutio install apps (its own updates). */
  @Command
  fun openPermission(invoke: Invoke) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      activity.startActivity(
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
      )
    }
    invoke.resolve()
  }

  /** The person asked from Settings: install now, showing the system's confirmation if it wants one. */
  @Command
  fun installNow(invoke: Invoke) {
    if (Updates.install(context, interactive = true)) invoke.resolve() else invoke.reject("no_pending_update")
  }
}

/** The staged update, kept in preferences so it survives the process (and the install). */
object Updates {
  private const val TAG = "Tutio"
  /** Quiet installs that failed for one build before it waits for the next one (or Settings). */
  private const val MAX_QUIET_TRIES = 3
  private val inFlight = AtomicBoolean(false)

  private fun prefs(ctx: Context) = ctx.getSharedPreferences("tutio-update", Context.MODE_PRIVATE)

  fun stage(ctx: Context, path: String, versionCode: Long) {
    val p = prefs(ctx)
    val edit = p.edit().putString("path", path)
    if (p.getLong("code", 0) != versionCode) {
      edit.putLong("code", versionCode).putInt("tries", 0).remove("result")
    }
    edit.apply()
  }

  fun clear(ctx: Context) = prefs(ctx).edit().clear().apply()

  private fun staged(ctx: Context): File? =
    prefs(ctx).getString("path", null)?.let(::File)?.takeIf { it.isFile }

  private fun mayInstall(ctx: Context) =
    Build.VERSION.SDK_INT < Build.VERSION_CODES.O || ctx.packageManager.canRequestPackageInstalls()

  /** Android 12 lets an app update itself without a tap (SessionParams.setRequireUserAction). */
  private fun canBeSilent() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

  fun blocked(ctx: Context): String? = when {
    staged(ctx) == null -> null
    !mayInstall(ctx) -> "permission"
    !canBeSilent() || prefs(ctx).getString("result", null) == "confirm" -> "confirm"
    else -> null
  }

  fun installQuietly(ctx: Context) {
    if (PlayerPlugin.watching || !canBeSilent() || !mayInstall(ctx)) return
    val p = prefs(ctx)
    // The system asked for a tap last time: it would again. Settings offers it instead.
    if (p.getString("result", null) == "confirm") return
    val tries = p.getInt("tries", 0)
    if (tries >= MAX_QUIET_TRIES) return
    if (staged(ctx) == null) return
    p.edit().putInt("tries", tries + 1).commit()
    install(ctx, interactive = false)
  }

  /** Starts an install session on a background thread. False when nothing is staged. */
  fun install(ctx: Context, interactive: Boolean): Boolean {
    val apk = staged(ctx) ?: return false
    if (!inFlight.compareAndSet(false, true)) return true
    Thread {
      try {
        commit(ctx, apk, interactive)
      } catch (e: Exception) {
        Log.w(TAG, "update install could not start", e)
        prefs(ctx).edit().putString("result", "failed").apply()
      } finally {
        inFlight.set(false)
      }
    }.start()
    return true
  }

  private fun commit(ctx: Context, apk: File, interactive: Boolean) {
    val installer = ctx.packageManager.packageInstaller
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
    params.setAppPackageName(ctx.packageName)
    params.setSize(apk.length())
    if (canBeSilent()) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
    val id = installer.createSession(params)
    try {
      installer.openSession(id).use { session ->
        session.openWrite("tutio.apk", 0, apk.length()).use { out ->
          apk.inputStream().use { it.copyTo(out) }
          session.fsync(out)
        }
        val done = Intent(ctx, UpdateReceiver::class.java).putExtra(UpdateReceiver.INTERACTIVE, interactive)
        // Mutable: the system adds the status to it. Explicit, so that is allowed.
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or
          (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
        session.commit(PendingIntent.getBroadcast(ctx, id, done, flags).intentSender)
      }
    } catch (e: Exception) {
      installer.abandonSession(id)
      throw e
    }
  }

  fun result(ctx: Context, value: String?) {
    val edit = prefs(ctx).edit()
    if (value == null) edit.remove("result") else edit.putString("result", value)
    edit.apply()
  }
}

/** Hears how an install session ended. A successful self-update replaces the process first. */
class UpdateReceiver : BroadcastReceiver() {
  companion object {
    const val INTERACTIVE = "interactive"
  }

  override fun onReceive(context: Context, intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    when (status) {
      PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        Updates.result(context, "confirm")
        // Only when the person asked (Settings): a quiet install never puts a window up.
        if (intent.getBooleanExtra(INTERACTIVE, false)) {
          val confirm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
          } else {
            @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
          }
          confirm?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)?.let(context::startActivity)
        }
      }
      PackageInstaller.STATUS_SUCCESS -> Updates.clear(context)
      else -> {
        Log.w("Tutio", "update install failed: $status ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
        // A refusal by the person (aborted) is theirs to change their mind on in Settings.
        Updates.result(context, if (status == PackageInstaller.STATUS_FAILURE_ABORTED) "confirm" else "failed")
      }
    }
  }
}
