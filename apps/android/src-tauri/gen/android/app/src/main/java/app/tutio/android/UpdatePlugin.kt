package app.tutio.android

import android.app.Activity
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.pm.PackageInfoCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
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
 * (`stage`); while the app is still on screen this copies it into a PackageInstaller session,
 * and the next time Tutio sits in the background with nothing playing it only commits that
 * session (quick, so the process isn't frozen halfway). Android installs it with no window and
 * no tap when Tutio updates itself on Android 12+ and may install apps (the "install unknown
 * apps" switch); it also checks the APK is signed like the installed app, so only our builds
 * get in. Anything that would need a tap waits for the person in Settings instead. If the
 * process dies before that moment (swiped away from recent apps), [UpdateJob] commits it.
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

  // The activity left the screen: in case the process dies before the timer above fires, a job
  // commits the update a little later. Here, not on the process-wide stop, which comes 0.7 s
  // later: a quick swipe from recent apps ends the process before that.
  override fun onStop(activity: AppCompatActivity) = Updates.scheduleQuiet(context)

  override fun onResume(activity: AppCompatActivity) = Updates.cancelQuiet(context)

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

  /**
   * Whether downloading now could cost the person money. Wi-Fi behind a VPN counts as free
   * (VPNs are marked metered by default since Android 10); no network at all counts as metered.
   */
  @Command
  fun network(invoke: Invoke) {
    val cm = context.getSystemService(ConnectivityManager::class.java)
    val caps = cm?.activeNetwork?.let { cm.getNetworkCapabilities(it) }
    val free = caps != null && (
      caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) ||
        (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
          (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)))
      )
    val result = JSObject()
    result.put("metered", !free)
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
  /** Quiet installs that failed for one build before waiting a day (Settings can still try). */
  private const val MAX_QUIET_FAILURES = 3
  private const val DAY_MS = 24 * 60 * 60 * 1000L
  /** In the background this long before committing: a quick trip to another app (a link,
   * the share sheet) and back doesn't get the app replaced under the person, and the sync the
   * page starts on leaving (1.5 s in) has finished. Under the ~10 s after which Android may
   * freeze a background app. If the process doesn't live that long, [UpdateJob] takes over. */
  private const val SETTLE_MS = 8000L
  private const val JOB_ID = 0x74757064 // "tupd"
  /** The job waits a little longer than the timer, so the timer wins while the process lives;
   * the deadline keeps Android from moving it to a much later batch. */
  private const val JOB_DELAY_MS = SETTLE_MS + 2_000
  private const val JOB_DEADLINE_MS = SETTLE_MS + 120_000
  /** A commit this recent is still installing: another one would trip Android's limit of one
   * silent update every 30 s, which then asks for a tap ("confirm") for this build. */
  private const val COMMIT_GRACE_MS = 2 * 60 * 1000L
  private val busy = AtomicBoolean(false)
  private val main = Handler(Looper.getMainLooper())

  private fun prefs(ctx: Context) = ctx.getSharedPreferences("tutio-update", Context.MODE_PRIVATE)

  private fun staged(ctx: Context): File? =
    prefs(ctx).getString("path", null)?.let(::File)?.takeIf { it.isFile }

  private fun mayInstall(ctx: Context) =
    Build.VERSION.SDK_INT < Build.VERSION_CODES.O || ctx.packageManager.canRequestPackageInstalls()

  /** Android 12 lets an app update itself without a tap (SessionParams.setRequireUserAction). */
  private fun canBeSilent() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

  private fun inBackground() =
    !ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

  /** Too many quiet failures lately: wait a day before trying quietly again. */
  private fun restingAfterFailures(ctx: Context): Boolean {
    val p = prefs(ctx)
    if (p.getInt("failures", 0) < MAX_QUIET_FAILURES) return false
    if (System.currentTimeMillis() - p.getLong("failedAt", 0) > DAY_MS) {
      p.edit().putInt("failures", 0).apply()
      return false
    }
    return true
  }

  fun stage(ctx: Context, path: String, versionCode: Long) {
    val p = prefs(ctx)
    if (p.getLong("code", 0) != versionCode) {
      abandonSession(ctx)
      p.edit()
        .putString("path", path)
        .putLong("code", versionCode)
        .putInt("failures", 0)
        .remove("result")
        .apply()
    } else {
      p.edit().putString("path", path).apply()
    }
    // Copy the APK into a session now, while the app runs: the background moment then only
    // has to commit it.
    if (!sessionReady(ctx)) background { prepareSession(ctx) }
  }

  fun clear(ctx: Context) {
    abandonSession(ctx)
    prefs(ctx).edit().clear().apply()
  }

  fun blocked(ctx: Context): String? = when {
    staged(ctx) == null -> null
    !mayInstall(ctx) -> "permission"
    !canBeSilent() || prefs(ctx).getString("result", null) == "confirm" -> "confirm"
    restingAfterFailures(ctx) -> "retry"
    else -> null
  }

  fun installQuietly(ctx: Context) {
    if (!canBeSilent()) return
    main.postDelayed({ if (quietInstallDue(ctx)) install(ctx, interactive = false) }, SETTLE_MS)
  }

  /** A quiet install may go ahead now: the app is in the background with no video open, and
   * nothing keeps the update from installing silently. */
  fun quietInstallDue(ctx: Context): Boolean =
    inBackground() && !PlayerPlugin.watching && quietPossible(ctx)

  /** Everything but the moment: a staged build newer than the installed one, not committed
   * already, that Android would install without a tap. */
  private fun quietPossible(ctx: Context): Boolean {
    if (!canBeSilent() || !mayInstall(ctx)) return false
    // The system asked for a tap last time: it would again. Settings offers it instead.
    if (prefs(ctx).getString("result", null) == "confirm") return false
    if (restingAfterFailures(ctx) || staged(ctx) == null) return false
    if (alreadyInstalled(ctx)) {
      clear(ctx)
      return false
    }
    return !committing(ctx)
  }

  /** The staged build is installed already (its success broadcast never came, or a job from
   * before the update ran): committing it again would only fail. */
  private fun alreadyInstalled(ctx: Context): Boolean {
    val code = prefs(ctx).getLong("code", 0)
    @Suppress("DEPRECATION")
    val info = ctx.packageManager.getPackageInfo(ctx.packageName, 0)
    return code in 1..PackageInfoCompat.getLongVersionCode(info)
  }

  /** This build was committed moments ago and Android is still installing it. */
  private fun committing(ctx: Context): Boolean {
    val p = prefs(ctx)
    if (p.getLong("committedCode", 0) != p.getLong("code", -1)) return false
    // Negative: the phone restarted since, so that install is long over.
    val since = SystemClock.elapsedRealtime() - p.getLong("committedAt", 0)
    return since in 0 until COMMIT_GRACE_MS
  }

  /** Android 12+: asks for [UpdateJob] in case the process dies before the quiet moment's timer
   * fires. Runs in the activity's onStop, so it never throws. */
  fun scheduleQuiet(ctx: Context) {
    try {
      if (!quietPossible(ctx)) return
      val job = JobInfo.Builder(JOB_ID, ComponentName(ctx, UpdateJob::class.java))
        .setMinimumLatency(JOB_DELAY_MS)
        .setOverrideDeadline(JOB_DEADLINE_MS)
        .build()
      ctx.getSystemService(JobScheduler::class.java)?.schedule(job)
    } catch (e: Exception) {
      Log.w(TAG, "quiet update job not scheduled", e)
    }
  }

  /** The app is on screen again (or the update went in): no job needed. */
  fun cancelQuiet(ctx: Context) {
    try {
      ctx.getSystemService(JobScheduler::class.java)?.cancel(JOB_ID)
    } catch (e: Exception) {
      Log.w(TAG, "quiet update job not cancelled", e)
    }
  }

  /**
   * Commits the update on a background thread. False when nothing is staged. A quiet install
   * looks once more right before committing: writing the session can take a few seconds, and
   * the person may be back by then. [done] (the job) runs once the attempt is over.
   */
  fun install(ctx: Context, interactive: Boolean, done: (() -> Unit)? = null): Boolean {
    if (staged(ctx) == null) return false
    if (!busy.compareAndSet(false, true)) {
      done?.invoke()
      return true
    }
    Thread {
      try {
        val id = if (sessionReady(ctx)) prefs(ctx).getInt("session", -1) else prepareSessionLocked(ctx)
        if (id < 0) return@Thread
        if (!interactive && !quietInstallDue(ctx)) return@Thread
        commit(ctx, id, interactive)
        // The job isn't needed any more; when this is the job, it ends by itself.
        if (done == null) cancelQuiet(ctx)
      } catch (e: Exception) {
        Log.w(TAG, "update install could not start", e)
        failed(ctx)
      } finally {
        busy.set(false)
        done?.invoke()
      }
    }.start()
    return true
  }

  private fun background(work: () -> Unit) {
    if (!busy.compareAndSet(false, true)) return
    Thread {
      try {
        work()
      } catch (e: Exception) {
        Log.w(TAG, "update session could not be prepared", e)
      } finally {
        busy.set(false)
      }
    }.start()
  }

  private fun prepareSession(ctx: Context) {
    prepareSessionLocked(ctx)
  }

  private fun sessionReady(ctx: Context): Boolean {
    val id = prefs(ctx).getInt("session", -1)
    if (id < 0) return false
    val info = ctx.packageManager.packageInstaller.getSessionInfo(id)
    // Fully staged: setStagingProgress(1) shows as 0.8 overall (the rest is the system's).
    return info != null && !info.isActive && info.progress >= 0.79f
  }

  /** A new session holding the staged APK, written and synced. Returns its id, or -1. */
  private fun prepareSessionLocked(ctx: Context): Int {
    val apk = staged(ctx) ?: return -1
    abandonSession(ctx)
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
        session.setStagingProgress(1f)
      }
    } catch (e: Exception) {
      installer.abandonSession(id)
      throw e
    }
    prefs(ctx).edit().putInt("session", id).apply()
    return id
  }

  private fun commit(ctx: Context, id: Int, interactive: Boolean) {
    val done = Intent(ctx, UpdateReceiver::class.java).putExtra(UpdateReceiver.INTERACTIVE, interactive)
    // Mutable: the system adds the status to it. Explicit, so that is allowed.
    val flags = PendingIntent.FLAG_UPDATE_CURRENT or
      (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
    ctx.packageManager.packageInstaller.openSession(id).use { session ->
      // A committed session is spent whatever happens: a retry needs a new one. Written now,
      // and synchronously: a successful install ends this process.
      val p = prefs(ctx)
      p.edit()
        .remove("session")
        .putLong("committedCode", p.getLong("code", 0))
        .putLong("committedAt", SystemClock.elapsedRealtime())
        .commit()
      session.commit(PendingIntent.getBroadcast(ctx, id, done, flags).intentSender)
    }
  }

  private fun abandonSession(ctx: Context) {
    val id = prefs(ctx).getInt("session", -1)
    if (id < 0) return
    prefs(ctx).edit().remove("session").apply()
    try {
      ctx.packageManager.packageInstaller.abandonSession(id)
    } catch (_: Exception) {
      // Already gone (committed, expired, or the system cleaned it up).
    }
  }

  fun failed(ctx: Context) {
    val p = prefs(ctx)
    p.edit()
      .putString("result", "failed")
      .putInt("failures", p.getInt("failures", 0) + 1)
      .putLong("failedAt", System.currentTimeMillis())
      .remove("committedCode")
      .remove("committedAt")
      .apply()
  }

  fun result(ctx: Context, value: String?) {
    val edit = prefs(ctx).edit().remove("committedCode").remove("committedAt")
    if (value == null) edit.remove("result") else edit.putString("result", value)
    edit.apply()
  }
}

/**
 * The quiet install's second chance. Swiping Tutio away from recent apps (or Android reclaiming
 * memory) ends the process, and the timer in [Updates.installQuietly] with it. This job, asked
 * for when the activity stops and cancelled when it comes back, then starts a fresh process a
 * little later that commits the session already written. Not persisted: after a restart the
 * update waits for the next time the app is left.
 */
class UpdateJob : JobService() {
  override fun onStartJob(params: JobParameters): Boolean {
    val ctx = applicationContext
    if (!Updates.quietInstallDue(ctx)) return false
    return Updates.install(ctx, interactive = false) { jobFinished(params, false) }
  }

  // Stopped early: the install looks again right before committing, and leaving the app next
  // time asks for another job.
  override fun onStopJob(params: JobParameters) = false
}

/** Hears how an install session ended. A successful self-update replaces the process first. */
class UpdateReceiver : BroadcastReceiver() {
  companion object {
    const val INTERACTIVE = "interactive"
  }

  override fun onReceive(context: Context, intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    val interactive = intent.getBooleanExtra(INTERACTIVE, false)
    when (status) {
      PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        Updates.result(context, "confirm")
        // Only when the person asked (Settings): a quiet install never puts a window up.
        if (interactive) {
          val confirm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
          } else {
            @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
          }
          confirm?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)?.let(context::startActivity)
        }
      }
      PackageInstaller.STATUS_SUCCESS -> Updates.clear(context)
      // The person said no to the system's window: theirs to change their mind on in Settings.
      PackageInstaller.STATUS_FAILURE_ABORTED -> Updates.result(context, "confirm")
      else -> {
        Log.w("Tutio", "update install failed: $status ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
        Updates.failed(context)
      }
    }
  }
}
