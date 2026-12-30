package app.tutio.android

import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.content.pm.SigningInfo
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.os.UserManager
import android.provider.Settings
import android.util.Log
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.IntentCompat
import androidx.core.content.pm.PackageInfoCompat
import androidx.core.os.HandlerCompat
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
import java.io.IOException
import java.util.UUID
import java.util.concurrent.Executors

/** What [NetworkRules.name] tells the network by. Outside the plugin, whose methods name no type that
 * a phone's Android might not have. */
private fun networkName(cm: ConnectivityManager?, caps: NetworkCapabilities?): String? {
  if (cm == null || caps == null) return null
  val ways = mapOf(
    "cell" to NetworkCapabilities.TRANSPORT_CELLULAR,
    "ethernet" to NetworkCapabilities.TRANSPORT_ETHERNET,
    "vpn" to NetworkCapabilities.TRANSPORT_VPN,
    "wifi" to NetworkCapabilities.TRANSPORT_WIFI,
  ).filterValues { caps.hasTransport(it) }.keys
  val link = cm.activeNetwork?.let { cm.getLinkProperties(it) }
  val gateways = link?.routes.orEmpty().filter { it.isDefaultRoute }.mapNotNull { it.gateway?.hostAddress }
  return NetworkRules.name(ways, gateways, link?.dnsServers.orEmpty().mapNotNull { it.hostAddress }, link?.domains)
}

@InvokeArg
class StageArgs {
  lateinit var path: String
  var versionCode: Long = 0
  /** Its version name, for Settings after a restart. */
  var version: String? = null
}

@InvokeArg
class HoldArgs {
  var ms: Long = 0
}

@InvokeArg
class NoticeArgs {
  var channel: String = ""
  var title: String = ""
  var install: String = ""
  var allow: String = ""
  var updated: String = ""
  var open: String = ""
}

/**
 * Installs Tutio's own updates without asking. Rust downloads the APK and checks its SHA-256;
 * `stage` checks it is a newer Tutio signed like this one and, while the app is still on
 * screen, copies it into a PackageInstaller session. The next time Tutio sits in the background
 * with nothing playing, only that session is committed (quick, so the process isn't frozen
 * halfway). Android installs it with no window and no tap when Tutio updates itself on Android
 * 12+ and may install apps (the "install unknown apps" switch). Anything that would need a tap
 * waits for the person instead: Settings, a notification when the app is left ([UpdateNotice]),
 * and a notice on the home page after a few days. If the process dies before the quiet moment
 * (swiped away from recent apps), [UpdateJob] commits it.
 */
@TauriPlugin
class UpdatePlugin(private var activity: Activity) : Plugin(activity) {
  companion object {
    @Volatile
    private var processObserverAdded = false
  }

  private val context: Context get() = activity.applicationContext

  override fun load(webView: WebView) {
    // Nothing waiting any more (installed meanwhile): its notification is stale. A tap on it is
    // picked up by MainActivity.
    UpdateNotice.opening(context)
    if (Updates.readyVersion(context) == null) UpdateNotice.cancel(context)
    // The whole app went to the background (all activities stopped): the quiet moment.
    // Registered once per process even if the activity/plugin is recreated.
    if (!processObserverAdded) {
      processObserverAdded = true
      val appContext = context
      Handler(Looper.getMainLooper()).post {
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
          override fun onStop(owner: LifecycleOwner) {
            Updates.installQuietly(appContext)
            // Also the moment to tell the person about an update only they can install.
            UpdateNotice.showIfWaiting(appContext)
          }
        })
      }
    }
  }

  // The activity left the screen: in case the process dies before the timer above fires, a job
  // commits the update a little later. Here, not on the process-wide stop, which comes 0.7 s
  // later: a quick swipe from recent apps ends the process before that.
  override fun onStop(activity: AppCompatActivity) = Updates.scheduleQuiet(context)

  // Back on screen: neither the timer nor the job may install now. A good moment to write the
  // session ahead, if the person just allowed installs in Android's settings.
  override fun onResume(activity: AppCompatActivity) {
    this.activity = activity
    // The person is in the app: the notification has done its job (and a tap on it later,
    // mid-film, would close the video). The dot and the home notice take over.
    UpdateNotice.cancel(context)
    Updates.cancelQuiet(context)
    Updates.backFromSettings(context)
    Updates.prepareAhead(context)
  }

  @Command
  fun stage(invoke: Invoke) {
    val args = invoke.parseArgs(StageArgs::class.java)
    Updates.stage(context, args.path, args.versionCode, args.version) { problem ->
      if (problem == null) invoke.resolve() else invoke.reject(problem)
    }
  }

  @Command
  fun clear(invoke: Invoke) {
    Updates.clear(context)
    invoke.resolve()
  }

  /**
   * `blocked`: what keeps the staged update from installing by itself, if anything; `ready`:
   * the version staged (an earlier run's too); `installedCode`: this app's versionCode;
   * `watching`: a video is open; `silent`: "Install now" would replace the app with no step
   * the person can cancel (Rust winds the app down first only then).
   */
  @Command
  fun state(invoke: Invoke) {
    val result = JSObject()
    Updates.blocked(context)?.let { result.put("blocked", it) }
    Updates.readyVersion(context)?.let { result.put("ready", it) }
    result.put("silent", Updates.installsSilently(context))
    result.put("installedCode", Updates.installedCode(context))
    result.put("watching", PlayerPlugin.watching)
    // Room for a download (Rust keeps updates in the app's own data, on this partition).
    result.put("freeBytes", context.filesDir.usableSpace)
    invoke.resolve(result)
  }

  /**
   * The page sent the person somewhere on purpose (a link, a file picker, the email with a
   * code): no quiet install for [HoldArgs.ms] even if they stay away. 0 lets go.
   */
  @Command
  fun hold(invoke: Invoke) {
    Updates.hold(context, invoke.parseArgs(HoldArgs::class.java).ms)
    invoke.resolve()
  }

  /**
   * `metered`: whether downloading now could cost the person money. Wi-Fi behind a VPN counts as
   * free (VPNs are marked metered by default since Android 10); no network at all counts as
   * metered. `name`: what tells this network from the others ([NetworkRules.name]).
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
    networkName(cm, caps)?.let { result.put("name", it) }
    invoke.resolve(result)
  }

  /**
   * The notification's texts in the app's language (the page sends them; Kotlin has no
   * translations). Answers `requested` (Tutio was opened from the notification: install now)
   * and, while the update needs the person, `waitingSince` (Unix ms) and `waitingVersion`.
   */
  @Command
  fun notice(invoke: Invoke) {
    val args = invoke.parseArgs(NoticeArgs::class.java)
    UpdateNotice.setTexts(context, args)
    UpdateNotice.askForNotifications(activity)
    val result = JSObject()
    result.put("requested", UpdateNotice.takeRequest())
    if (UpdateNotice.reason(context) != null) {
      result.put("waitingSince", UpdateNotice.waitingSince(context))
      Updates.readyVersion(context)?.let { result.put("waitingVersion", it) }
    }
    invoke.resolve(result)
  }

  /** Android 8+: the per-app switch that lets Tutio install apps (its own updates). */
  @Command
  fun openPermission(invoke: Invoke) {
    UpdateNotice.seen(context)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      // Turning the switch on would otherwise install the update under the person while they
      // are still in Android's settings. Ends when they come back (onResume).
      Updates.holdForSettings(context)
      activity.startActivity(
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
      )
    }
    invoke.resolve()
  }

  /** The person asked from Settings: install now, showing the system's confirmation if it wants one. */
  @Command
  fun installNow(invoke: Invoke) {
    UpdateNotice.seen(context)
    if (Updates.install(context, interactive = true)) invoke.resolve() else invoke.reject("no_pending_update")
  }
}

/** The staged update, kept in preferences so it survives the process (and the install). */
object Updates {
  private const val TAG = "Tutio"
  /** In the background this long before committing: a quick trip to another app (a link,
   * the share sheet) and back doesn't get the app replaced under the person, and the sync the
   * page starts on leaving (1.5 s in) has finished. Under the ~10 s after which Android may
   * freeze a background app. If the process doesn't live that long, [UpdateJob] takes over. */
  private const val SETTLE_MS = 8000L
  private const val JOB_ID = 0x74757064 // "tupd"
  /** The job waits a little longer than the timer, so the timer wins while the process lives;
   * the deadline keeps Android from moving it to a much later batch. */
  private const val JOB_DELAY_MS = SETTLE_MS + 2_000
  private const val JOB_WINDOW_MS = 120_000L
  private const val SETTINGS_HOLD_MS = 10 * 60 * 1000L
  /** Beyond the APK's own size: what installing needs besides (as in Rust's download check). */
  private const val SPACE_MARGIN = 32 * 1024 * 1024L
  /** Set by the developer-verification check when an install fails (Android 16.1+). */
  private const val VERIFICATION_REASON = "android.content.pm.extra.DEVELOPER_VERIFICATION_FAILURE_REASON"
  private const val VERIFICATION_NETWORK = 1
  private const val VERIFICATION_BLOCKED = 2

  private val main = Handler(Looper.getMainLooper())
  /** Tags the timer's callback, so coming back cancels it. */
  private val TIMER = Any()
  /** Writing sessions and committing them, one at a time and in order: "Install now" tapped
   * while the session is still being written waits for it instead of doing nothing. */
  private val worker = Executors.newSingleThreadExecutor()
  /** Android's confirmation for the session committed last, while it waits for the person
   * (this process only). The person may leave it with Home: Android 11 keeps that screen in
   * its own task and brings it back in front of any newer one, so "Install now" shows this one
   * again instead of committing a new session the old screen would hide. */
  @Volatile private var confirmation: Pair<Int, Intent>? = null

  private fun prefs(ctx: Context) = ctx.getSharedPreferences("tutio-update", Context.MODE_PRIVATE)

  /** Which boot this is (Settings.Global.BOOT_COUNT, API 24+); null when the phone doesn't say. */
  private fun boot(ctx: Context): Int? = try {
    Settings.Global.getInt(ctx.contentResolver, Settings.Global.BOOT_COUNT, -1).takeIf { it >= 0 }
  } catch (e: Exception) {
    Log.w(TAG, "boot count unknown", e)
    null
  }

  /** Beside each value of the elapsed clock (holds, the last commit): the boot it is from. */
  private const val BOOT = "Boot"

  /** The elapsed-clock value saved under [key], unless it is from another boot (the clock
   * started over, so it would look current): [UpdateRules.thisBoot]. */
  private fun clockValue(ctx: Context, key: String): Long? {
    val p = prefs(ctx)
    val value = if (p.contains(key)) p.getLong(key, 0) else null
    val savedBoot = if (p.contains(key + BOOT)) p.getInt(key + BOOT, -1).takeIf { it >= 0 } else null
    return UpdateRules.thisBoot(value, savedBoot, boot(ctx))
  }

  private fun SharedPreferences.Editor.putClock(ctx: Context, key: String, value: Long): SharedPreferences.Editor {
    putLong(key, value)
    boot(ctx)?.let { putInt(key + BOOT, it) } ?: remove(key + BOOT)
    return this
  }

  private fun SharedPreferences.Editor.removeClock(key: String): SharedPreferences.Editor = remove(key).remove(key + BOOT)

  private fun staged(ctx: Context): File? =
    prefs(ctx).getString("path", null)?.let(::File)?.takeIf { it.isFile }

  private fun mayInstall(ctx: Context) =
    Build.VERSION.SDK_INT < Build.VERSION_CODES.O || ctx.packageManager.canRequestPackageInstalls()

  /** Android 12 lets an app update itself without a tap (SessionParams.setRequireUserAction),
   * except on phones that refused it already (Xiaomi's HyperOS rejects such sessions with
   * "Permission denied"); a system update there gets another try. */
  private fun canBeSilent(ctx: Context) =
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
      prefs(ctx).getString("noSilent", null) != Build.FINGERPRINT

  private fun inBackground() =
    !ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

  fun installedCode(ctx: Context): Long {
    @Suppress("DEPRECATION")
    val info = ctx.packageManager.getPackageInfo(ctx.packageName, 0)
    return PackageInfoCompat.getLongVersionCode(info)
  }

  /** Samsung's Auto Blocker (One UI 6.1.1+, often on by default) also keeps the "install
   * unknown apps" switch from turning on: Settings says where to turn it off. */
  private fun autoBlockerLikely() =
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
      Build.MANUFACTURER.equals("samsung", ignoreCase = true)

  /** Too many quiet failures lately: wait a day before trying quietly again. */
  private fun restingAfterFailures(ctx: Context): Boolean {
    val p = prefs(ctx)
    if (!UpdateRules.tooManyFailures(p.getInt("failures", 0))) return false
    if (UpdateRules.restOver(p.getLong("failedAt", 0), System.currentTimeMillis())) {
      p.edit().putInt("failures", 0).apply()
      return false
    }
    return true
  }

  /** The system asked for a tap: Settings offers it. A day later one more quiet try, since what
   * asked (a busy verifier, another installer's claim) may have passed. */
  private fun waitingForTap(ctx: Context): Boolean {
    val p = prefs(ctx)
    return UpdateRules.waitingForTap(p.getString("result", null), p.getLong("confirmAt", 0), System.currentTimeMillis())
  }

  /**
   * Takes the APK Rust downloaded (hash already checked) if it really is the next Tutio: this
   * app, the build the feed announced, newer than the installed one, signed by the same key.
   * Anything else would install as the same version again and again, or fail every time.
   * [done] gets null, or the error the page shows. What can't be read here passes: Android
   * checks it again when installing, and a wrong refusal would stop every update for good.
   */
  fun stage(ctx: Context, path: String, versionCode: Long, version: String?, done: (String?) -> Unit) {
    worker.execute {
      val problem = try {
        checkApk(ctx, File(path), versionCode)
      } catch (e: Exception) {
        Log.w(TAG, "update APK not checked here; Android checks it when installing", e)
        null
      }
      if (problem != null) {
        Log.w(TAG, "update APK rejected: $problem")
        done(problem)
        return@execute
      }
      val p = prefs(ctx)
      if (p.getLong("code", 0) != versionCode) {
        abandonSession(ctx)
        p.edit()
          .putString("path", path)
          .putLong("code", versionCode)
          .putString("version", version)
          .putInt("failures", 0)
          .remove("result")
          .remove("confirmAt")
          .apply()
      } else {
        p.edit().putString("path", path).putString("version", version).apply()
      }
      done(null)
      prepareLocked(ctx)
    }
  }

  /** Copies the staged APK into a session while the app runs, when it will install by itself:
   * the background moment then only has to commit it. Otherwise "Install now" writes it. Not
   * during a video: tens of MB written beside the stream; the next return to the app does it. */
  fun prepareAhead(ctx: Context) {
    worker.execute { prepareLocked(ctx) }
  }

  private fun prepareLocked(ctx: Context) {
    try {
      if (staged(ctx) != null && !PlayerPlugin.watching && quietPossible(ctx) && !sessionReady(ctx)) {
        prepareSessionLocked(ctx)
      }
    } catch (e: Exception) {
      Log.w(TAG, "update session could not be prepared", e)
      if (outOfSpace(ctx, e)) failed(ctx, "space")
    }
  }

  @Suppress("DEPRECATION")
  private fun checkApk(ctx: Context, apk: File, code: Long): String? {
    val pm = ctx.packageManager
    val signed = Build.VERSION.SDK_INT >= Build.VERSION_CODES.P
    val flags = if (signed) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES
    val archive = pm.getPackageArchiveInfo(apk.path, flags)
    if (archive == null) {
      Log.w(TAG, "update APK not readable here; Android checks it when installing")
      return null
    }
    val archiveCode = PackageInfoCompat.getLongVersionCode(archive)
    if (archive.packageName != ctx.packageName || archiveCode != code || archiveCode <= installedCode(ctx)) {
      return "update_mismatch"
    }
    // A build for a newer Android than this phone's: it would fail at every install.
    if ((archive.applicationInfo?.minSdkVersion ?: 0) > Build.VERSION.SDK_INT) return "update_device"
    if (!signed) {
      // Android 7-8.1: no rotation yet, the signer must simply be the same.
      val theirs = archive.signatures.orEmpty().map { it.toCharsString() }.toSet()
      val ours = pm.getPackageInfo(ctx.packageName, PackageManager.GET_SIGNATURES)
        .signatures.orEmpty().map { it.toCharsString() }.toSet()
      if (UpdateRules.signedByAnotherKey(theirs, ours)) return "update_signature"
    } else {
      // The signers' history too: a rotation Android accepts keeps the old key in it.
      val installed = pm.getPackageInfo(ctx.packageName, PackageManager.GET_SIGNING_CERTIFICATES)
      val theirs = signers(archive.signingInfo)
      val ours = signers(installed.signingInfo)
      if (UpdateRules.signedByAnotherKey(theirs, ours)) return "update_signature"
    }
    return null
  }

  private fun signers(info: SigningInfo?): Set<String> {
    if (info == null) return emptySet()
    val certs = if (info.hasMultipleSigners()) info.apkContentsSigners else info.signingCertificateHistory
    return certs.orEmpty().map { it.toCharsString() }.toSet()
  }

  /** The version staged and still to install, if any. */
  fun readyVersion(ctx: Context): String? {
    if (staged(ctx) == null || alreadyInstalled(ctx)) return null
    return prefs(ctx).getString("version", null)
  }

  /** The staged build's versionCode (0: none). */
  fun stagedCode(ctx: Context): Long = prefs(ctx).getLong("code", 0)

  /** Inside a hold (the page sent the person elsewhere on purpose) or right after a commit
   * (Android is installing it, or showing its own screen): not the moment for a notification. */
  fun busyElsewhere(ctx: Context) = holdLeft(ctx) > 0 || committing(ctx)

  /** "Install now" would replace the app with no step the person can cancel: a session that
   * asks for no tap, nothing keeping it from going in. Anything else may bring up Android's
   * dialog (or fail), and the app must not be wound down for it. */
  fun installsSilently(ctx: Context): Boolean = try {
    readyVersion(ctx) != null && UpdateRules.silentInstall(
      blocked = blocked(ctx),
      confirmationPending = confirmation != null,
      readySessionSilent = if (sessionReady(ctx)) prefs(ctx).getBoolean("sessionSilent", false) else null,
      committing = committing(ctx),
    )
  } catch (e: Exception) {
    // Not known: not silent (the rest of the state still answers).
    Log.w(TAG, "whether the update installs silently is unknown", e)
    false
  }

  /** Forgets the staged update. Keeps what was learned about the phone itself. */
  fun clear(ctx: Context) {
    confirmation = null
    UpdateNotice.cancel(ctx)
    abandonSession(ctx)
    val p = prefs(ctx)
    val noSilent = p.getString("noSilent", null)
    p.edit().clear().apply { noSilent?.let { putString("noSilent", it) } }.apply()
  }

  /** What keeps the staged update from installing by itself, most decisive first: what no tap
   * fixes (`unverified`, `incompatible`: another key's copy, `device`: this phone can't take
   * the build), the install switch (`restricted` when a parent or employer turned it off, or
   * Android refused an install for such a policy that is still on), a full phone, then a tap. */
  fun blocked(ctx: Context): String? {
    if (staged(ctx) == null) return null
    val result = prefs(ctx).getString("result", null)
    return when {
      UpdateRules.refusesQuietly(result) -> result
      !mayInstall(ctx) -> when {
        restricted(ctx) -> "restricted"
        autoBlockerLikely() -> "autoblocker"
        else -> "permission"
      }
      result == "restricted" && restricted(ctx) -> "restricted"
      result == "space" && !roomFor(ctx) -> "space"
      !canBeSilent(ctx) || waitingForTap(ctx) -> "confirm"
      restingAfterFailures(ctx) -> "retry"
      else -> null
    }
  }

  /** Family Link, a work profile or another device policy forbids installing apps: the
   * switch can't be turned on, so Tutio doesn't ask for it. */
  private fun restricted(ctx: Context): Boolean {
    val um = ctx.getSystemService(UserManager::class.java) ?: return false
    // DISALLOW_INSTALL_APPS: what Android answers INSTALL_FAILED_USER_RESTRICTED for.
    return um.hasUserRestriction(UserManager.DISALLOW_INSTALL_APPS) ||
      um.hasUserRestriction(UserManager.DISALLOW_INSTALL_UNKNOWN_SOURCES) ||
      (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
        um.hasUserRestriction(UserManager.DISALLOW_INSTALL_UNKNOWN_SOURCES_GLOBALLY))
  }

  /** Room for installing the staged APK: its copy in a session, and a margin. */
  private fun roomFor(ctx: Context): Boolean {
    val apk = staged(ctx) ?: return true
    return ctx.filesDir.usableSpace >= apk.length() + SPACE_MARGIN
  }

  /** An install that broke off because the phone is full. */
  private fun outOfSpace(ctx: Context, e: Exception): Boolean {
    val text = generateSequence<Throwable>(e) { it.cause }.joinToString { it.message.orEmpty() }
    return (e is IOException && (text.contains("ENOSPC") || text.contains("No space", ignoreCase = true))) ||
      !roomFor(ctx)
  }

  /** No quiet install until [ms] from now (at most half an hour, 0 lets go). In preferences, so
   * a job in a fresh process sees it too. */
  fun hold(ctx: Context, ms: Long) {
    val edit = prefs(ctx).edit()
    if (ms <= 0) {
      edit.removeClock("holdUntil")
    } else {
      // Two reasons to wait (a link, then the emailed code): the later end counts.
      val now = SystemClock.elapsedRealtime()
      edit.putClock(ctx, "holdUntil", UpdateRules.holdUntil(now, ms, clockValue(ctx, "holdUntil") ?: 0))
    }
    edit.apply()
  }

  /** In the background, kept from installing only by a hold: the job looks again when it ends. */
  fun heldInBackground(ctx: Context) = inBackground() && holdLeft(ctx) > 0

  /** Tutio sent the person to Android's install switch: no quiet install while they are there,
   * ten minutes at most (they may go home from there instead of coming back). Kept apart from
   * the page's holds: coming back ends this one only, and leaving Tutio afterwards is the next
   * quiet moment. */
  fun holdForSettings(ctx: Context) {
    prefs(ctx).edit().putClock(ctx, "settingsHoldUntil", SystemClock.elapsedRealtime() + SETTINGS_HOLD_MS).apply()
  }

  fun backFromSettings(ctx: Context) {
    val p = prefs(ctx)
    if (p.contains("settingsHoldUntil")) p.edit().removeClock("settingsHoldUntil").apply()
  }

  /** What is left of a hold; 0 when none (or set before the phone restarted). */
  private fun holdLeft(ctx: Context): Long {
    val now = SystemClock.elapsedRealtime()
    return maxOf(
      left((clockValue(ctx, "holdUntil") ?: 0) - now),
      left((clockValue(ctx, "settingsHoldUntil") ?: 0) - now),
    )
  }

  private fun left(ms: Long) = UpdateRules.left(ms)

  fun installQuietly(ctx: Context) {
    if (!canBeSilent(ctx)) return
    main.removeCallbacksAndMessages(TIMER)
    HandlerCompat.postDelayed(main, { if (quietInstallDue(ctx)) install(ctx, interactive = false) }, TIMER, SETTLE_MS)
  }

  /** A quiet install may go ahead now: the app is in the background with no video open, the
   * page isn't holding it back, and nothing keeps the update from installing silently. */
  fun quietInstallDue(ctx: Context): Boolean =
    inBackground() && !PlayerPlugin.watching && holdLeft(ctx) == 0L && quietPossible(ctx)

  /** Everything but the moment: a staged build newer than the installed one, not committed
   * already, that Android would install without a tap. */
  private fun quietPossible(ctx: Context): Boolean {
    if (!canBeSilent(ctx) || !mayInstall(ctx)) return false
    val result = prefs(ctx).getString("result", null)
    if (UpdateRules.refusesQuietly(result) || waitingForTap(ctx)) return false
    if (restingAfterFailures(ctx) || staged(ctx) == null) return false
    if (alreadyInstalled(ctx)) {
      clear(ctx)
      return false
    }
    return !committing(ctx)
  }

  /** The staged build is installed already (its success broadcast never came, or a job from
   * before the update ran): committing it again would only fail. */
  private fun alreadyInstalled(ctx: Context): Boolean =
    prefs(ctx).getLong("code", 0) in 1..installedCode(ctx)

  /** A build was committed moments ago and Android is still installing it (a newer one staged
   * meanwhile waits: committing it now would trip the limit, or abandon the one going in). */
  private fun committing(ctx: Context): Boolean =
    UpdateRules.committing(clockValue(ctx, "committedAt"), SystemClock.elapsedRealtime())


  /** Android 12+: asks for [UpdateJob] in case the process dies before the quiet moment's timer
   * fires, or after a hold ends with the person still away. Runs in the activity's onStop, so
   * it never throws. */
  fun scheduleQuiet(ctx: Context) {
    try {
      if (!quietPossible(ctx)) return
      val wait = maxOf(JOB_DELAY_MS, holdLeft(ctx) + 2_000)
      val job = JobInfo.Builder(JOB_ID, ComponentName(ctx, UpdateJob::class.java))
        .setMinimumLatency(wait)
        .setOverrideDeadline(wait + JOB_WINDOW_MS)
        .build()
      ctx.getSystemService(JobScheduler::class.java)?.schedule(job)
    } catch (e: Exception) {
      Log.w(TAG, "quiet update job not scheduled", e)
    }
  }

  /** The app is on screen again (or the update went in): neither the timer nor the job. */
  fun cancelQuiet(ctx: Context) {
    main.removeCallbacksAndMessages(TIMER)
    try {
      ctx.getSystemService(JobScheduler::class.java)?.cancel(JOB_ID)
    } catch (e: Exception) {
      Log.w(TAG, "quiet update job not cancelled", e)
    }
  }

  /**
   * Commits the update, after whatever the worker is doing. False when nothing is staged. A
   * quiet install looks once more right before committing: writing the session can take a few
   * seconds, and the person may be back by then. [done] (the job) runs once the attempt is over.
   */
  fun install(ctx: Context, interactive: Boolean, done: (() -> Unit)? = null): Boolean {
    if (staged(ctx) == null) return false
    worker.execute {
      try {
        // Already going in: Android closes the app any moment now.
        if (committing(ctx)) return@execute
        if (interactive && showPendingConfirmation(ctx)) return@execute
        if (!interactive && !quietInstallDue(ctx)) return@execute
        val id = if (sessionReady(ctx)) prefs(ctx).getInt("session", -1) else prepareSessionLocked(ctx)
        if (id < 0) return@execute
        if (!interactive && !quietInstallDue(ctx)) return@execute
        commit(ctx, id, interactive)
        // The job isn't needed any more; when this is the job, it ends by itself.
        if (done == null) cancelQuiet(ctx)
      } catch (e: Exception) {
        Log.w(TAG, "update install could not start", e)
        failed(ctx, if (outOfSpace(ctx, e)) "space" else "failed")
      } finally {
        done?.invoke()
      }
    }
    return true
  }

  fun awaitConfirmation(session: Int, intent: Intent) {
    confirmation = session to intent
  }

  fun forgetConfirmation() {
    confirmation = null
  }

  private fun showPendingConfirmation(ctx: Context): Boolean {
    val (id, intent) = confirmation ?: return false
    if (!isLastCommit(ctx, id) || ctx.packageManager.packageInstaller.getSessionInfo(id) == null) {
      confirmation = null
      return false
    }
    UpdateNotice.expectReopen(ctx)
    return showSystemScreen(ctx, intent)
  }

  private fun sessionReady(ctx: Context): Boolean {
    val id = prefs(ctx).getInt("session", -1)
    if (id < 0) return false
    // Written from another file (the same build downloaded again): write it anew.
    if (prefs(ctx).getString("sessionOf", null) != staged(ctx)?.let(::stamp)) return false
    val info = ctx.packageManager.packageInstaller.getSessionInfo(id)
    // Fully staged: setStagingProgress(1) shows as 0.8 overall (the rest is the system's).
    return info != null && !info.isActive && info.progress >= 0.79f
  }

  /** A new session holding the staged APK, written and synced. Returns its id, or -1. Every
   * other session of Tutio's goes first: ones left by a process that died while writing, or
   * waiting for a tap nobody gave, count against Android's limit of 50. */
  private fun prepareSessionLocked(ctx: Context): Int {
    val apk = staged(ctx) ?: return -1
    abandonSession(ctx)
    val installer = ctx.packageManager.packageInstaller
    val p = prefs(ctx)
    confirmation = null
    val inFlight = if (committing(ctx)) p.getInt("lastSession", -1) else -1
    for (other in installer.mySessions) {
      if (other.sessionId == inFlight) continue
      // Tutio's own cleanup: the "aborted" it sends back is not the person saying no.
      if (other.sessionId == p.getInt("lastSession", -1)) p.edit().remove("lastSession").commit()
      try {
        installer.abandonSession(other.sessionId)
      } catch (_: Exception) {
        // Committed already, or gone.
      }
    }
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
    params.setAppPackageName(ctx.packageName)
    params.setSize(apk.length())
    val silent = canBeSilent(ctx)
    if (silent) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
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
    // Cleared or replaced while it was written: it is for nothing.
    if (staged(ctx)?.path != apk.path) {
      installer.abandonSession(id)
      return -1
    }
    prefs(ctx).edit().putInt("session", id).putBoolean("sessionSilent", silent).putString("sessionOf", stamp(apk)).apply()
    return id
  }

  private fun stamp(apk: File) = "${apk.path}:${apk.length()}:${apk.lastModified()}"

  /** Whether a session's status is about the install Tutio last committed (not one it
   * abandoned, or an older one). */
  fun isLastCommit(ctx: Context, session: Int) =
    session >= 0 && session == prefs(ctx).getInt("lastSession", -1)

  private fun commit(ctx: Context, id: Int, interactive: Boolean) {
    val p = prefs(ctx)
    val done = Intent(ctx, UpdateReceiver::class.java)
      .putExtra(UpdateReceiver.SESSION, id)
      .putExtra(UpdateReceiver.INTERACTIVE, interactive)
      .putExtra(UpdateReceiver.SILENT, p.getBoolean("sessionSilent", false))
    // Mutable: the system adds the status to it. Explicit, so that is allowed.
    val flags = PendingIntent.FLAG_UPDATE_CURRENT or
      (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
    // The person asked: once the new version is in, bring them back to Tutio.
    if (interactive) UpdateNotice.expectReopen(ctx)
    ctx.packageManager.packageInstaller.openSession(id).use { session ->
      // A committed session is spent whatever happens: a retry needs a new one. Written now,
      // and synchronously: a successful install ends this process.
      p.edit()
        .remove("session")
        .putInt("lastSession", id)
        .putClock(ctx, "committedAt", SystemClock.elapsedRealtime())
        .commit()
      try {
        session.commit(PendingIntent.getBroadcast(ctx, id, done, flags).intentSender)
      } catch (e: Exception) {
        // Never committed: nothing is installing, so nothing may wait for it (the next install
        // and "Install now" would be skipped for COMMIT_GRACE_MS). The caller reports the failure.
        p.edit().removeClock("committedAt").commit()
        runCatching { session.abandon() }
        throw e
      }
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

  /** How a commit ended, kept for diagnosis (`adb shell run-as app.tutio.android cat
   * shared_prefs/tutio-update.xml`); the commit is over either way. */
  fun settled(ctx: Context, status: Int, message: String?) {
    prefs(ctx).edit()
      .putInt("lastStatus", status)
      .putString("lastMessage", message?.take(300))
      .putLong("lastAt", System.currentTimeMillis())
      .removeClock("committedAt")
      .apply()
  }

  /** A failed quiet install: counts toward the day's rest; [kind] "space" also tells Settings. */
  fun failed(ctx: Context, kind: String = "failed") {
    val p = prefs(ctx)
    p.edit()
      .putString("result", kind)
      .putInt("failures", p.getInt("failures", 0) + 1)
      .putLong("failedAt", System.currentTimeMillis())
      .apply()
  }

  fun result(ctx: Context, value: String?) {
    val edit = prefs(ctx).edit()
    if (value == null) edit.remove("result") else edit.putString("result", value)
    if (value == "confirm") edit.putLong("confirmAt", System.currentTimeMillis())
    edit.apply()
  }

  /** This phone refused a session that asked for no tap: from now on (until a system update)
   * sessions leave it to the system, which asks. */
  fun refuseSilent(ctx: Context) {
    prefs(ctx).edit().putString("noSilent", Build.FINGERPRINT).apply()
  }

  /** The system's own screen for a pending install (its confirmation, or why it was blocked).
   * Only when the person asked: a quiet install never puts a window up. False when it couldn't
   * be shown (Android 10+ won't open it once Tutio is in the background). */
  fun showSystemScreen(ctx: Context, intent: Intent): Boolean {
    val screen = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
      ?: return false
    if (inBackground() && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) return false
    // It opens the installer, nothing of Tutio's: no access to Tutio's files goes with it.
    screen.removeFlags(
      Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
        Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or Intent.FLAG_GRANT_PREFIX_URI_PERMISSION,
    )
    return try {
      ctx.startActivity(screen.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
      true
    } catch (e: Exception) {
      Log.w(TAG, "install screen not shown", e)
      false
    }
  }

  internal fun verificationReason(intent: Intent) = intent.getIntExtra(VERIFICATION_REASON, -1)
  internal const val UNVERIFIED = VERIFICATION_BLOCKED
  internal const val VERIFIER_OFFLINE = VERIFICATION_NETWORK
}

/**
 * The one thing the updater ever says by itself: when an update can't install without the
 * person (Android 7-11 always ask; Android 12+ until Tutio may install apps), a notification
 * the first time the app is left after it is ready, and once more a few days later if it is
 * still waiting. Never while the person is in the app, never for something a tap won't fix.
 * A tap opens Tutio, whose page installs it the way the Settings button does. On Android 13+
 * it shows only if the person allowed Tutio's notifications, which Tutio asks for as it opens
 * with such an update waiting ([askForNotifications]); the page's notice on the home page
 * covers the rest.
 */
object UpdateNotice {
  private const val TAG = "Tutio"
  private const val CHANNEL = "updates"
  private const val ID = 0x74757065 // "tupe"
  /** Its own id: the install's success, which may arrive after it, clears the other one. */
  private const val ID_UPDATED = 0x74757066
  const val ACTION = "app.tutio.android.INSTALL_UPDATE"
  private const val TOKEN = "token"
  private const val REMIND_MS = 3 * 24 * 60 * 60 * 1000L
  /** How long after pressing Install the new version still opens by itself. */
  private const val REOPEN_MS = 5 * 60 * 1000L
  /** Request code of the notifications prompt; its answer needs no handling. */
  private const val ASK_CODE = 0x7475
  /** Prompts closed without an answer before Tutio stops asking. */
  private const val ASKS = 3
  private const val ASK_AGAIN_MS = 24 * 60 * 60 * 1000L

  /** Opened from the notification and not yet handed to the page. */
  @Volatile private var requested = false

  /** Separate from the update's preferences: those are wiped when an update is cleared. */
  private fun prefs(ctx: Context) = ctx.getSharedPreferences("tutio-notice", Context.MODE_PRIVATE)

  fun setTexts(ctx: Context, texts: NoticeArgs) {
    if (texts.title.isBlank()) return
    val p = prefs(ctx)
    val renamed = p.getString("channel", null) != texts.channel
    p.edit()
      .putString("channel", texts.channel)
      .putString("title", texts.title)
      .putString("install", texts.install)
      .putString("allow", texts.allow)
      .putString("updated", texts.updated)
      .putString("open", texts.open)
      .apply()
    if (renamed) ensureChannel(ctx)
  }

  /** The person asked for this install (Settings, the notice, the notification): once the new
   * version is in, bring them back to Tutio instead of leaving them on the home screen. */
  fun expectReopen(ctx: Context) {
    prefs(ctx).edit().putLong("reopenAt", System.currentTimeMillis()).commit()
  }

  /** The new version is installed (MY_PACKAGE_REPLACED, in the new process). Android 7-9 open
   * Tutio again; Android 10+ won't let an app open itself from the background, so a
   * notification offers it. Only right after an install the person started. */
  fun updated(ctx: Context) {
    val p = prefs(ctx)
    val at = p.getLong("reopenAt", 0)
    p.edit().remove("reopenAt").apply()
    if (System.currentTimeMillis() - at !in 0..REOPEN_MS) return
    val open = Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    try {
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
        ctx.startActivity(open)
        return
      }
      val manager = NotificationManagerCompat.from(ctx)
      if (!manager.areNotificationsEnabled()) return
      ensureChannel(ctx)
      val tap = PendingIntent.getActivity(
        ctx, 1, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
      val notification = NotificationCompat.Builder(ctx, CHANNEL)
        .setSmallIcon(android.R.drawable.stat_sys_download_done)
        .setContentTitle(p.getString("updated", null)?.takeIf { it.isNotBlank() } ?: "Tutio was updated")
        .setContentText(p.getString("open", null)?.takeIf { it.isNotBlank() } ?: "Tap to open it.")
        .setContentIntent(tap)
        .setAutoCancel(true)
        .setTimeoutAfter(REOPEN_MS)
        .setPriority(NotificationCompat.PRIORITY_LOW)
        .build()
      manager.notify(ID_UPDATED, notification)
    } catch (e: Exception) {
      Log.w(TAG, "Tutio not reopened after its update", e)
    }
  }

  /** What a tap would do, when the update waits for the person: `install` or `allow`.
   * Quiet installs that kept failing (`retry`) count too: the person's own try lets Android
   * show what stops it. */
  fun reason(ctx: Context): String? {
    if (Updates.readyVersion(ctx) == null) return null
    return when (Updates.blocked(ctx)) {
      "confirm", "retry" -> "install"
      "permission", "autoblocker" -> "allow"
      else -> null
    }
  }

  /** Since when (Unix ms) the staged build has waited for the person: from the first time it
   * needed them, per build, so a newer one starts its own count. */
  fun waitingSince(ctx: Context): Long {
    val p = prefs(ctx)
    val code = Updates.stagedCode(ctx)
    if (p.getLong("waitCode", 0) != code) {
      p.edit().putLong("waitCode", code).putLong("waitAt", System.currentTimeMillis()).apply()
    }
    return p.getLong("waitAt", System.currentTimeMillis())
  }

  /** An install the person started ended without going in: nothing to reopen after. */
  fun forgetReopen(ctx: Context) {
    prefs(ctx).edit().remove("reopenAt").apply()
  }

  /** Android 13+ starts apps with notifications off. Ask someone whose update waits for a tap,
   * as Tutio opens (the page calls `notice` then): leaving the app afterwards is when the
   * notification would come. An answer ends it ("Don't allow" leaves Android's rationale flag
   * set; "Allow" turns them on); a prompt closed without one (Home, back) is asked again a day
   * later at the soonest, three times at most. */
  fun askForNotifications(activity: Activity) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    try {
      val ctx = activity.applicationContext
      val p = prefs(ctx)
      val asks = p.getInt("asks", 0)
      if (asks >= ASKS) return
      val permission = android.Manifest.permission.POST_NOTIFICATIONS
      if (NotificationManagerCompat.from(ctx).areNotificationsEnabled() ||
        (asks > 0 && ActivityCompat.shouldShowRequestPermissionRationale(activity, permission))
      ) {
        if (asks > 0) p.edit().putInt("asks", ASKS).apply()
        return
      }
      // Closing the prompt brings the page back, which calls `notice` again at once.
      if (asks > 0 && System.currentTimeMillis() - p.getLong("askedAt", 0) in 0 until ASK_AGAIN_MS) return
      if (reason(ctx) == null || PlayerPlugin.watching || Updates.busyElsewhere(ctx)) return
      p.edit().putInt("asks", asks + 1).putLong("askedAt", System.currentTimeMillis()).commit()
      activity.runOnUiThread {
        ActivityCompat.requestPermissions(activity, arrayOf(permission), ASK_CODE)
      }
    } catch (e: Exception) {
      Log.w(TAG, "notification permission not asked", e)
    }
  }

  /** The person acted on this update already (Settings or the home notice): the notification
   * only comes back as the later reminder. */
  fun seen(ctx: Context) {
    val p = prefs(ctx)
    val code = Updates.stagedCode(ctx)
    if (code == 0L || (p.getLong("code", 0) == code && p.getInt("count", 0) > 0)) return
    p.edit().putLong("code", code).putInt("count", 1).putLong("at", System.currentTimeMillis()).apply()
    cancel(ctx)
  }

  /** [now]: the person just asked for this install and Android's own screen couldn't open
   * (Tutio is in the background by then): the notification stands in for it, whatever was
   * posted before. */
  fun showIfWaiting(ctx: Context, now: Boolean = false) {
    try {
      val why = reason(ctx)
      if (why == null) {
        cancel(ctx)
        return
      }
      waitingSince(ctx)
      // Not with a video open (a tap would close it), nor while the person is somewhere
      // Tutio sent them, or Android is installing or asking already.
      if (PlayerPlugin.watching || (!now && Updates.busyElsewhere(ctx))) return
      val p = prefs(ctx)
      val code = Updates.stagedCode(ctx)
      val time = System.currentTimeMillis()
      val count = if (p.getLong("code", 0) == code) p.getInt("count", 0) else 0
      val due = now || count == 0 || (count == 1 && time - p.getLong("at", 0) >= REMIND_MS)
      if (!due) return
      val manager = NotificationManagerCompat.from(ctx)
      if (!manager.areNotificationsEnabled()) return
      ensureChannel(ctx)
      val token = UUID.randomUUID().toString()
      val open = Intent(ctx, MainActivity::class.java)
        .setAction(ACTION)
        .putExtra(TOKEN, token)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      val tap = PendingIntent.getActivity(
        ctx, 0, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
      val title = p.getString("title", null) ?: "A new version of Tutio is ready"
      val body = if (why == "install") {
        p.getString("install", null) ?: "Tap to install it."
      } else {
        p.getString("allow", null) ?: "Tap to let Tutio install its updates."
      }
      val notification = NotificationCompat.Builder(ctx, CHANNEL)
        .setSmallIcon(android.R.drawable.stat_sys_download_done)
        .setContentTitle(title)
        .setContentText(body)
        .setStyle(NotificationCompat.BigTextStyle().bigText(body))
        .setContentIntent(tap)
        .setAutoCancel(true)
        .setOnlyAlertOnce(true)
        .setPriority(NotificationCompat.PRIORITY_LOW)
        .build()
      // Written before posting: a second stop moments later must not post it twice.
      p.edit().putLong("code", code).putInt("count", maxOf(count, if (now) 1 else count + 1)).putLong("at", time)
        .putString(TOKEN, token).commit()
      manager.notify(ID, notification)
    } catch (e: Exception) {
      // SecurityException included (notifications turned off as it was posted).
      Log.w(TAG, "update notification not shown", e)
    }
  }

  fun cancel(ctx: Context) {
    try {
      NotificationManagerCompat.from(ctx).cancel(ID)
    } catch (e: Exception) {
      Log.w(TAG, "update notification not cancelled", e)
    }
  }

  /** The activity got [intent]. Only our own notification counts: MainActivity is exported,
   * so the token it carries must be the one last posted (and is good once). */
  fun opened(ctx: Context, intent: Intent?) {
    if (intent?.action != ACTION) return
    val token = intent.getStringExtra(TOKEN)
    val p = prefs(ctx)
    if (token != null && token == p.getString(TOKEN, null)) {
      p.edit().remove(TOKEN).apply()
      requested = true
    }
    intent.action = null
  }

  /** Tutio is open: "Tutio was updated, tap to open it" has done its job. */
  fun opening(ctx: Context) {
    try {
      NotificationManagerCompat.from(ctx).cancel(ID_UPDATED)
    } catch (e: Exception) {
      Log.w(TAG, "update notification not cancelled", e)
    }
  }

  fun takeRequest(): Boolean {
    val was = requested
    requested = false
    return was
  }

  /** Android 8+: the channel, named in the app's language, quiet (no sound). */
  private fun ensureChannel(ctx: Context) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val name = prefs(ctx).getString("channel", null)?.takeIf { it.isNotBlank() } ?: "Updates"
    val channel = NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_LOW)
    ctx.getSystemService(NotificationManager::class.java)?.createNotificationChannel(channel)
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
    if (!Updates.quietInstallDue(ctx)) {
      // Held a while longer (the person renewed it, or another link): come back when it ends.
      if (Updates.heldInBackground(ctx)) Handler(Looper.getMainLooper()).post { Updates.scheduleQuiet(ctx) }
      return false
    }
    return Updates.install(ctx, interactive = false) { jobFinished(params, false) }
  }

  // Stopped early: the install looks again right before committing, and leaving the app next
  // time asks for another job.
  override fun onStopJob(params: JobParameters) = false
}

/** Tutio's new version is in (sent to the new version itself). */
class UpdatedReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) UpdateNotice.updated(context)
  }
}

/** Hears how an install session ended. A successful self-update replaces the process first. */
class UpdateReceiver : BroadcastReceiver() {
  companion object {
    const val SESSION = "session"
    const val INTERACTIVE = "interactive"
    /** The session asked for no tap (USER_ACTION_NOT_REQUIRED). */
    const val SILENT = "silent"
  }

  override fun onReceive(context: Context, intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    val message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
    val interactive = intent.getBooleanExtra(INTERACTIVE, false)
    val silent = intent.getBooleanExtra(SILENT, false)
    val verification = Updates.verificationReason(intent)
    val session = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, intent.getIntExtra(SESSION, -1))
    // A session Tutio abandoned itself, or an older one: not news about the current install.
    // A success always is (the new version is in, whichever session brought it).
    if (status != PackageInstaller.STATUS_SUCCESS && !Updates.isLastCommit(context, session)) {
      Log.i("Tutio", "update session $session ended (status=$status), not the current one")
      return
    }
    Updates.settled(context, status, message)
    if (status != PackageInstaller.STATUS_SUCCESS) {
      Log.w("Tutio", "update install ended: status=$status verification=$verification $message")
    }
    if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
      Updates.awaitConfirmation(session, intent)
    } else {
      Updates.forgetConfirmation()
      if (status != PackageInstaller.STATUS_SUCCESS) UpdateNotice.forgetReopen(context)
    }
    when {
      status == PackageInstaller.STATUS_SUCCESS -> Updates.clear(context)
      // Android's developer verification blocked it: no tap will help. When the person asked,
      // the system's screen says why.
      verification == Updates.UNVERIFIED -> {
        Updates.result(context, "unverified")
        if (interactive) Updates.showSystemScreen(context, intent)
      }
      // The verifier couldn't be reached: not this build's fault, nothing to count. Next time.
      verification == Updates.VERIFIER_OFFLINE ->
        if (interactive && status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
          Updates.showSystemScreen(context, intent)
        }
      // HyperOS refuses sessions that ask for no tap before showing anything. Learn it once,
      // and when the person asked, go again the ordinary way (the system's confirmation).
      silent && status != PackageInstaller.STATUS_PENDING_USER_ACTION &&
        message?.contains("Permission denied", ignoreCase = true) == true -> {
        Updates.refuseSilent(context)
        if (interactive) Updates.install(context, interactive = true)
      }
      status == PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        Updates.result(context, "confirm")
        // The person asked: Android's screen. A quiet install that turns out to need a tap, or
        // a screen Android won't open from the background: the notification says so.
        if (!interactive) {
          UpdateNotice.showIfWaiting(context)
        } else if (!Updates.showSystemScreen(context, intent)) {
          UpdateNotice.showIfWaiting(context, now = true)
        }
      }
      // The person said no to the system's window: theirs to change their mind on in Settings.
      // A quiet one the system broke off counts toward the day's rest, so it isn't retried at
      // every quiet moment.
      status == PackageInstaller.STATUS_FAILURE_ABORTED ->
        if (interactive) Updates.result(context, "confirm") else Updates.failed(context)
      // Final verdicts (signed by another key: only reinstalling from the site helps; this
      // phone can't take the build) stop the tries; anything else counts toward the day's rest.
      else -> {
        val legacy = if (intent.hasExtra(LEGACY_STATUS)) intent.getIntExtra(LEGACY_STATUS, 0) else null
        val kind = UpdateRules.resultFor(status, legacy, message)
        if (UpdateRules.refusesQuietly(kind)) Updates.result(context, kind) else Updates.failed(context, kind)
      }
    }
  }
}

/** Android's internal install result on the status intent (PackageInstaller.EXTRA_LEGACY_STATUS,
 * a system API: not in the SDK, but filled in by PackageInstallerSession for every app). */
private const val LEGACY_STATUS = "android.content.pm.extra.LEGACY_STATUS"
