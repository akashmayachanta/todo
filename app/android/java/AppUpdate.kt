// Copied into gen/android by scripts/android-native.mjs. Edit it here, not there.
//
// App updates on Android (src-tauri/src/updates.rs). The app can't install an APK
// itself: that needs REQUEST_INSTALL_PACKAGES, and with it Play Protect flagged the
// app as harmful. So the server's tasks.apk goes to Android's DownloadManager,
// with the device token in a header, into Download/Tasks. When it's done, the
// user taps the download's notification. Android's installer then opens, Play
// Protect may warn, and "Install anyway" installs it over this app. The APK must
// be signed with the same key, or Android refuses it.
package dev.tasks.app

import android.app.DownloadManager
import android.content.Context
import android.net.Uri
import android.os.Environment

object AppUpdate {
  private const val PREFS = "tasks-update"
  private const val LAST_ID = "download-id"

  /** Starts the download and returns its id. Removes the last update's download first. */
  fun download(context: Context, url: String, token: String, version: String): Long {
    val dm = context.getSystemService(DownloadManager::class.java)
    val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val last = prefs.getLong(LAST_ID, -1L)
    // remove() also deletes the file, so old APKs don't pile up in Download/Tasks.
    if (last >= 0) dm.remove(last)

    val request = DownloadManager.Request(Uri.parse(url))
      .addRequestHeader("Authorization", "Bearer $token")
      .setTitle("Tasks $version")
      .setDescription("Tap when done to install the update")
      .setMimeType("application/vnd.android.package-archive")
      .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
      .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, "Tasks/tasks-$version.apk")
    val id = dm.enqueue(request)
    prefs.edit().putLong(LAST_ID, id).apply()
    return id
  }
}
