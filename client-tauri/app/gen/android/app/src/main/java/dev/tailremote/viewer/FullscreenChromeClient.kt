package dev.tailremote.viewer

import android.graphics.Bitmap
import android.net.Uri
import android.view.View
import android.webkit.ConsoleMessage
import android.webkit.GeolocationPermissions
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebView

/**
 * Wry refuses to show full-screen content. This hands it to the activity and
 * passes everything that [RustWebChromeClient] handles on to it.
 */
class FullscreenChromeClient(
  private val wry: WebChromeClient,
  private val onShow: (View, CustomViewCallback) -> Unit,
  private val onHide: () -> Unit
) : WebChromeClient() {
  override fun onShowCustomView(view: View, callback: CustomViewCallback) = onShow(view, callback)

  override fun onHideCustomView() = onHide()

  override fun onPermissionRequest(request: PermissionRequest) = wry.onPermissionRequest(request)

  override fun getDefaultVideoPoster(): Bitmap? = wry.defaultVideoPoster

  override fun onJsAlert(view: WebView, url: String, message: String, result: JsResult): Boolean =
    wry.onJsAlert(view, url, message, result)

  override fun onJsConfirm(view: WebView, url: String, message: String, result: JsResult): Boolean =
    wry.onJsConfirm(view, url, message, result)

  override fun onJsPrompt(
    view: WebView,
    url: String,
    message: String,
    defaultValue: String,
    result: JsPromptResult
  ): Boolean = wry.onJsPrompt(view, url, message, defaultValue, result)

  override fun onGeolocationPermissionsShowPrompt(origin: String, callback: GeolocationPermissions.Callback) =
    wry.onGeolocationPermissionsShowPrompt(origin, callback)

  override fun onShowFileChooser(
    webView: WebView,
    filePathCallback: ValueCallback<Array<Uri>>,
    fileChooserParams: FileChooserParams
  ): Boolean = wry.onShowFileChooser(webView, filePathCallback, fileChooserParams)

  override fun onConsoleMessage(consoleMessage: ConsoleMessage): Boolean = wry.onConsoleMessage(consoleMessage)

  override fun onReceivedTitle(view: WebView, title: String) = wry.onReceivedTitle(view, title)
}
