package dev.tailremote.viewer

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.webkit.WebChromeClient
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

class MainActivity : TauriActivity() {
  private var webView: WebView? = null
  private var multicastLock: WifiManager.MulticastLock? = null
  private var fullscreenView: View? = null
  private var fullscreenCallback: WebChromeClient.CustomViewCallback? = null

  // The host list has already searched by the time the user answers, so it has
  // to start over once the local network opens up.
  private val localNetworkRequest =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
      if (granted) webView?.reload()
    }

  private val leaveFullscreenOnBack = object : OnBackPressedCallback(true) {
    override fun handleOnBackPressed() = hideFullscreen()
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    // The UI is always dark, so the bar icons have to stay light.
    val bars = SystemBarStyle.dark(Color.TRANSPARENT)
    enableEdgeToEdge(bars, bars)
    super.onCreate(savedInstanceState)
    keepClearOfSystemBars()

    multicastLock = applicationContext.getSystemService(WifiManager::class.java)
      ?.createMulticastLock("tailremote-discovery")
      ?.apply { setReferenceCounted(false) }

    if (savedInstanceState == null) requestLocalNetwork()
  }

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
    // Wry sets its own client right after this call.
    webView.post {
      val wry = RustWebChromeClient(this, (webView as RustWebView).id)
      webView.webChromeClient = FullscreenChromeClient(wry, ::showFullscreen, ::hideFullscreen)
    }
  }

  // Without the lock, Wi-Fi drops the mDNS answers that discovery waits for.
  override fun onStart() {
    super.onStart()
    multicastLock?.acquire()
  }

  override fun onStop() {
    multicastLock?.release()
    super.onStop()
  }

  /** Pages from hosts cannot know about the bars, cutout and keyboard here. */
  private fun keepClearOfSystemBars() {
    val content = findViewById<View>(android.R.id.content)
    content.setBackgroundColor(Color.rgb(0x09, 0x09, 0x0b))
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val area = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
      )
      view.setPadding(area.left, area.top, area.right, area.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  private fun showFullscreen(view: View, callback: WebChromeClient.CustomViewCallback) {
    if (fullscreenView != null) {
      callback.onCustomViewHidden()
      return
    }
    fullscreenView = view
    fullscreenCallback = callback
    view.setBackgroundColor(Color.BLACK)
    // Inside the content, so it stays clear of the cutout and keyboard too.
    findViewById<ViewGroup>(android.R.id.content).addView(
      view,
      ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
    )
    WindowCompat.getInsetsController(window, view).apply {
      systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      hide(WindowInsetsCompat.Type.systemBars())
    }
    // Added last, it goes before Wry's callback that leaves the page.
    onBackPressedDispatcher.addCallback(this, leaveFullscreenOnBack)
  }

  /** The page and the Back button both end up here. */
  private fun hideFullscreen() {
    val view = fullscreenView ?: return
    val callback = fullscreenCallback
    fullscreenView = null
    fullscreenCallback = null
    leaveFullscreenOnBack.remove()
    (view.parent as? ViewGroup)?.removeView(view)
    WindowCompat.getInsetsController(window, window.decorView).show(WindowInsetsCompat.Type.systemBars())
    callback?.onCustomViewHidden()
  }

  /** From Android 17 on, apps reach the local network only with permission. */
  private fun requestLocalNetwork() {
    if (Build.VERSION.SDK_INT < 37) return
    val permission = Manifest.permission.ACCESS_LOCAL_NETWORK
    if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
      localNetworkRequest.launch(permission)
    }
  }
}
