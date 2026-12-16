// Copied into gen/android by scripts/android-native.mjs. Edit it here, not there.
//
// The app's own Tauri plugin ("tasks-android" in app/src-tauri/src/android.rs):
// schedules reminders, reports whether Android will deliver them on time, and
// opens the settings that fix it. A tapped reminder's task goes to Rust from here,
// and so does what a home screen widget or an app icon shortcut asked for
// (HomeWidgets.kt). Rust tells the widgets to reload through refreshWidgets,
// and starts an update's download through downloadUpdate (AppUpdate.kt).
package dev.tasks.app

import android.app.Activity
import android.app.ActivityManager
import android.net.ConnectivityManager
import org.json.JSONObject
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.webkit.WebView
import androidx.core.app.NotificationManagerCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class ScheduleArgs {
  var dataDir: String = ""
  var reminders: String = "[]"
}

@InvokeArg
class SettingArgs {
  var kind: String = ""
}

@InvokeArg
class UpdateArgs {
  var url: String = ""
  var token: String = ""
  var version: String = ""
}

@TauriPlugin
class TasksPlugin(private val activity: Activity) : Plugin(activity) {
  override fun load(webView: WebView) {
    Reminders.ensureChannel(activity)
    SyncWorker.enqueue(activity)
    BackgroundSync.armAlarm(activity)
    AppShortcuts.publish(activity)
    takeTask(activity.intent)
  }

  override fun onNewIntent(intent: Intent) {
    takeTask(intent)
  }

  private fun takeTask(intent: Intent?) {
    if (intent == null) return
    intent.getStringExtra(HomeWidgets.EXTRA_VIEW)?.let {
      intent.removeExtra(HomeWidgets.EXTRA_VIEW)
      Native.openView(it)
    }
    intent.getStringExtra(HomeWidgets.EXTRA_QUICK_ADD)?.let {
      intent.removeExtra(HomeWidgets.EXTRA_QUICK_ADD)
      Native.openQuickAdd(it)
    }
    val id = intent.getStringExtra(Reminders.EXTRA_TASK) ?: return
    intent.removeExtra(Reminders.EXTRA_TASK)
    Native.openTask(id)
  }

  @Command
  fun refreshWidgets(invoke: Invoke) {
    HomeWidgets.refreshAll(activity.applicationContext)
    invoke.resolve()
  }

  @Command
  fun schedule(invoke: Invoke) {
    val args = invoke.parseArgs(ScheduleArgs::class.java)
    Reminders.setDataDir(activity, args.dataDir)
    Reminders.schedule(activity, args.reminders)
    invoke.resolve()
  }

  /** Hands the server's APK to DownloadManager (AppUpdate.kt). */
  @Command
  fun downloadUpdate(invoke: Invoke) {
    val args = invoke.parseArgs(UpdateArgs::class.java)
    try {
      AppUpdate.download(activity, args.url, args.token, args.version)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.message ?: e.toString())
    }
  }

  @Command
  fun health(invoke: Invoke) {
    val power = activity.getSystemService(PowerManager::class.java)
    val ret = JSObject()
    ret.put("notifications", NotificationManagerCompat.from(activity).areNotificationsEnabled())
    ret.put("exactAlarms", Reminders.canExact(activity))
    ret.put("batteryUnrestricted", power.isIgnoringBatteryOptimizations(activity.packageName))
    // What else stops the closed-app sync: Battery Saver (informational), the app
    // set to "Restricted" in the background, Data Saver blocking its data.
    ret.put("powerSave", power.isPowerSaveMode)
    ret.put(
      "backgroundRestricted",
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && activity.getSystemService(ActivityManager::class.java).isBackgroundRestricted,
    )
    ret.put(
      "dataSaver",
      activity.getSystemService(ConnectivityManager::class.java).restrictBackgroundStatus == ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED,
    )
    ret.put("lastBackgroundSync", BackgroundSync.last(activity) ?: JSONObject.NULL)
    invoke.resolve(ret)
  }

  @Command
  fun openSetting(invoke: Invoke) {
    val kind = invoke.parseArgs(SettingArgs::class.java).kind
    val pkg = activity.packageName
    val intent = when {
      kind == "notifications" && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O ->
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, pkg)
      kind == "exactAlarms" && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
        Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:$pkg"))
      kind == "battery" ->
        Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$pkg"))
      kind == "dataSaver" ->
        Intent(Settings.ACTION_IGNORE_BACKGROUND_DATA_RESTRICTIONS_SETTINGS, Uri.parse("package:$pkg"))
      else -> null
    }
    try {
      activity.startActivity(intent ?: appDetails(pkg))
    } catch (_: Exception) {
      activity.startActivity(appDetails(pkg))
    }
    invoke.resolve()
  }

  private fun appDetails(pkg: String) = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$pkg"))
}
