package com.cadence.player

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import android.graphics.Bitmap
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.net.Uri
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

class MainActivity : TauriActivity() {
  private var webView: WebView? = null
  /** A song another app asked Cadence to play, until the app takes it (see takeOpenedFile). */
  @Volatile private var opened: String? = null
  /** The pairing link the camera opened (handed to the page once). */
  @Volatile private var pairLink: String? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    // Cadence is always dark: light status-bar and navigation icons, whatever the phone's own theme
    // (the default picks dark icons in light mode, unreadable on Cadence's background).
    val bars = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
    enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
    super.onCreate(savedInstanceState)
    // Android 15+ draws apps under the status and gesture bars; keep Cadence's page clear of them,
    // with the app's own dark colour behind the bars.
    val content = findViewById<android.view.View>(android.R.id.content)
    content.setBackgroundColor(android.graphics.Color.parseColor("#10111A"))
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
    // Cadence plays the music stored on the phone, so it needs permission to read audio files,
    // and (Android 13+) to show the playback notification. When the user answers, the app regains
    // focus and rescans (see the window focus handler in the app).
    val wanted = mutableListOf(
      if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_AUDIO else Manifest.permission.READ_EXTERNAL_STORAGE
    )
    if (Build.VERSION.SDK_INT >= 33) wanted += Manifest.permission.POST_NOTIFICATIONS
    val missing = wanted.filter { ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED }
    if (missing.isNotEmpty()) {
      prefs().edit().putBoolean("askedMusic", true).apply()
      ActivityCompat.requestPermissions(this, missing.toTypedArray(), 1)
    }

    // Back goes back inside Cadence (closes Now Playing, returns to the last page). With nowhere
    // left to go, Cadence moves to the background like other music players, so playback and the
    // page you were on stay as they are.
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val view = webView
        if (view == null) {
          moveTaskToBack(true)
          return
        }
        view.evaluateJavascript("window.__cadenceBack ? window.__cadenceBack() : false") { handled ->
          if (handled != "true") moveTaskToBack(true)
        }
      }
    })

    // Notification and lock-screen buttons go to the player in the app.
    PlaybackService.onCommand = { command ->
      runOnUiThread {
        webView?.evaluateJavascript("window.__cadenceMedia && window.__cadenceMedia(${JSONObject.quote(command)})", null)
      }
    }

    // Opened from a file manager ("Open with Cadence"), but not when Android merely recreates the
    // app or it's reopened from the recent apps.
    if (savedInstanceState == null && (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0) openFrom(intent)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    openFrom(intent)
  }

  /** A song shared with Cadence: find the file (off the main thread) and tell the app. */
  private fun openFrom(intent: Intent?) {
    if (intent?.action != Intent.ACTION_VIEW) return
    val uri = intent.data ?: return
    if (uri.scheme == "cadence") {
      // A pairing link (the computer's QR code): the page reads it and asks before pairing.
      synchronized(this@MainActivity) { pairLink = uri.toString() }
      runOnUiThread { webView?.evaluateJavascript("window.__cadencePair && window.__cadencePair()", null) }
      return
    }
    Thread {
      val path = runCatching { localPath(uri) }.onFailure { android.util.Log.w("Cadence", "can't open $uri", it) }.getOrNull()
        ?: return@Thread
      synchronized(this@MainActivity) { opened = path }
      // If the app isn't running yet, it takes the song when it starts.
      runOnUiThread { webView?.evaluateJavascript("window.__cadenceOpen && window.__cadenceOpen()", null) }
    }.start()
  }

  /**
   * The file behind a song another app opened. File managers usually hand over a link of their
   * own rather than the path; the song is found in Android's media index by its name, and
   * only songs that aren't in it (an e-mail attachment) are copied into Cadence's own storage.
   */
  private fun localPath(uri: Uri): String? {
    if (uri.scheme == "file") return uri.path
    val readable = { p: String? -> p?.takeIf { File(it).canRead() } }
    // Android's media index (and some file managers) give the path itself.
    runCatching {
      contentResolver.query(uri, arrayOf(MediaStore.MediaColumns.DATA), null, null, null)?.use { c ->
        if (c.moveToFirst()) readable(c.getString(0))?.let { return it }
      }
    }
    var name: String? = null
    var size = -1L
    contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
      if (c.moveToFirst()) {
        name = c.getString(0)
        if (!c.isNull(1)) size = c.getLong(1)
      }
    }
    val fileName = name ?: uri.lastPathSegment?.substringAfterLast('/') ?: return null
    // Songs of that name; the file's own size tells same-named ones apart ("01 Intro.flac"), as
    // the index doesn't always know it yet.
    val named = mutableListOf<String>()
    contentResolver.query(
      MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
      arrayOf(MediaStore.MediaColumns.DATA),
      "${MediaStore.MediaColumns.DISPLAY_NAME} = ?",
      arrayOf(fileName),
      null,
    )?.use { c ->
      while (c.moveToNext()) readable(c.getString(0))?.let { named += it }
    }
    val found = if (size > 0) named.firstOrNull { File(it).length() == size } else named.singleOrNull()
    if (found != null) return found
    android.util.Log.i("Cadence", "$fileName isn't in the media index; playing a copy")
    val copy = File(File(filesDir, "Opened").apply { mkdirs() }, fileName.replace('/', '_'))
    contentResolver.openInputStream(uri)?.use { input -> copy.outputStream().use { input.copyTo(it) } } ?: return null
    return copy.path
  }

  private fun prefs() = getSharedPreferences("cadence", MODE_PRIVATE)

  private val musicPermission =
    if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_AUDIO else Manifest.permission.READ_EXTERNAL_STORAGE

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
    webView.addJavascriptInterface(Bridge(), "CadenceAndroid")
    // wry sets its own client right after this; wrap it on the next turn of the main thread.
    webView.post { if (webView.webViewClient !is Survivor) webView.webViewClient = Survivor(webView.webViewClient) }
  }

  /**
   * wry's client, plus what to do when the WebView's drawing process dies (killed for memory, a GPU
   * driver crash). Unhandled, Android ends the whole app with it and the music stops; handled, the
   * playback service plays on and the screen is rebuilt (wry recreates its page as it does when the
   * activity is recreated).
   */
  private inner class Survivor(private val inner: WebViewClient) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
      inner.shouldInterceptRequest(view, request)

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
      inner.shouldOverrideUrlLoading(view, request)

    override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) = inner.onPageStarted(view, url, favicon)

    override fun onPageFinished(view: WebView, url: String) = inner.onPageFinished(view, url)

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) =
      inner.onReceivedError(view, request, error)

    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
      android.util.Log.w("Cadence", "The page's process ended (crashed: ${detail.didCrash()}); rebuilding the screen")
      (view.parent as? android.view.ViewGroup)?.removeView(view)
      view.destroy()
      if (webView === view) webView = null
      if (!isFinishing && !isDestroyed) recreate()
      return true
    }
  }

  /** Called from the app's JavaScript with what's playing. */
  inner class Bridge {
    /** The song another app asked Cadence to play, once ("" when there's none). */
    @JavascriptInterface
    fun takeOpenedFile(): String = synchronized(this@MainActivity) { opened.also { opened = null } } ?: ""

    /** The pairing link the camera opened ("" if none), handed over once. */
    @JavascriptInterface
    fun takePairLink(): String = synchronized(this@MainActivity) { pairLink.also { pairLink = null } } ?: ""

    /** SD cards and USB drives that are plugged in, for the folder browser: [{path, name}]. */
    @JavascriptInterface
    fun storageVolumes(): String {
      val out = JSONArray()
      val storage = getSystemService(android.os.storage.StorageManager::class.java)
      for (v in storage.storageVolumes) {
        val mounted = v.state == android.os.Environment.MEDIA_MOUNTED || v.state == android.os.Environment.MEDIA_MOUNTED_READ_ONLY
        if (v.isPrimary || !mounted) continue
        val path = if (Build.VERSION.SDK_INT >= 30) v.directory?.path else v.uuid?.let { "/storage/$it" }
        if (path != null) out.put(JSONObject().put("path", path).put("name", v.getDescription(this@MainActivity)))
      }
      return out.toString()
    }

    /** Whether Cadence may read the music on the phone. */
    @JavascriptInterface
    fun hasMusicPermission(): Boolean =
      ContextCompat.checkSelfPermission(this@MainActivity, musicPermission) == PackageManager.PERMISSION_GRANTED

    /** Asks for it; once Android stops asking (denied before), opens Cadence's settings page instead. */
    @JavascriptInterface
    fun requestMusicPermission() {
      runOnUiThread {
        val canAsk = !prefs().getBoolean("askedMusic", false) ||
          ActivityCompat.shouldShowRequestPermissionRationale(this@MainActivity, musicPermission)
        if (canAsk) {
          prefs().edit().putBoolean("askedMusic", true).apply()
          ActivityCompat.requestPermissions(this@MainActivity, arrayOf(musicPermission), 2)
        } else {
          startActivity(
            android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
          )
        }
      }
    }

    /** The colour behind the status and navigation bars, to match the theme (e.g. true black). */
    @JavascriptInterface
    fun setBackground(color: String) {
      runCatching { android.graphics.Color.parseColor(color) }.onSuccess { c ->
        runOnUiThread { findViewById<android.view.View>(android.R.id.content).setBackgroundColor(c) }
      }
    }

    /** Sync with computer: keeps the copying going with the screen off while `running`. */
    @JavascriptInterface
    fun syncProgress(running: Boolean, text: String, done: Int, total: Int) {
      runCatching { SyncService.report(this@MainActivity, running, text, done, total) }
    }

    /** Whether the phone is plugged in (charging) and connected to Wi-Fi, for auto-sync. */
    @JavascriptInterface
    fun isChargingOnWifi(): Boolean = runCatching {
      val battery = registerReceiver(null, android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED))
      val plugged = battery?.getIntExtra(android.os.BatteryManager.EXTRA_PLUGGED, 0) ?: 0
      if (plugged == 0) return@runCatching false
      val cm = getSystemService(android.net.ConnectivityManager::class.java)
      val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return@runCatching false
      caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI)
    }.getOrDefault(false)

    @JavascriptInterface
    fun getPlayOnBluetooth(): Boolean = PlaybackService.playOnBluetooth(this@MainActivity)

    @JavascriptInterface
    fun setPlayOnBluetooth(on: Boolean) {
      prefs().edit().putBoolean("playOnBluetooth", on).apply()
    }

    @JavascriptInterface
    fun update(json: String) {
      val o = JSONObject(json)
      PlaybackService.title = o.optString("title")
      PlaybackService.artist = o.optString("artist")
      PlaybackService.album = o.optString("album")
      PlaybackService.artPath = o.optString("art")
      PlaybackService.playing = o.optBoolean("playing")
      PlaybackService.positionMs = (o.optDouble("position", 0.0) * 1000).toLong()
      PlaybackService.durationMs = (o.optDouble("duration", 0.0) * 1000).toLong()
      PlaybackService.reportedAt = android.os.SystemClock.elapsedRealtime()
      PlaybackService.quality = o.optString("quality")
      PlaybackService.accent = o.optString("accent")
      PlaybackService.update(this@MainActivity)
    }

    /**
     * Hands a downloaded update to Android's installer. The first time, Android asks to allow
     * installs from Cadence; the answer brings the user back here to tap Update again.
     */
    @JavascriptInterface
    fun installApk(path: String): String {
      if (Build.VERSION.SDK_INT >= 26 && !packageManager.canRequestPackageInstalls()) {
        runOnUiThread {
          startActivity(
            android.content.Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName"))
          )
        }
        return "permission"
      }
      val uri = androidx.core.content.FileProvider.getUriForFile(this@MainActivity, "$packageName.fileprovider", java.io.File(path))
      val intent = android.content.Intent(android.content.Intent.ACTION_VIEW)
        .setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION or android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
      runOnUiThread { startActivity(intent) }
      return "installing"
    }
  }
}
