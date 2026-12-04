package dev.laufey.android;

import android.content.MutableContextWrapper;
import android.net.Uri;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewParent;
import android.webkit.ConsoleMessage;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import androidx.webkit.ScriptHandler;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;
import java.util.HashSet;
import java.util.Set;

final class LaufeyWindow {
  private static final String BRIDGE = "__laufeyHost";
  private static final String UPDATE_PAGE =
      "<!doctype html><meta name=viewport content='width=device-width'>"
          + "<title>Update Android System WebView</title>"
          + "<p>This app needs a newer Android System WebView. Update it from the Play Store.";

  final int id;
  final MutableContextWrapper context;
  final String initScript;
  final Set<String> origins = new HashSet<>();
  WebView view;
  HostActivity host;
  String title = "";
  boolean wantVisible;
  private ScriptHandler script;
  private boolean listening;
  private String lastUrl;
  private int width;
  private int height;

  LaufeyWindow(int id, String initScript) {
    this.id = id;
    this.initScript = initScript;
    context = new MutableContextWrapper(LaufeyHost.app);
    view = createView();
  }

  static boolean bridgeSupported() {
    return WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)
        && WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT);
  }

  private WebView createView() {
    WebView created = new WebView(context);
    WebSettings settings = created.getSettings();
    settings.setJavaScriptEnabled(true);
    settings.setDomStorageEnabled(true);
    created.setWebViewClient(
        new WebViewClient() {
          @Override
          public void onPageFinished(WebView v, String url) {
            if (v != view) {
              return;
            }
            if (url != null && (url.startsWith("http://") || url.startsWith("https://"))) {
              lastUrl = url;
            }
            LaufeyHost.nativeOnPageLoad(id);
          }

          @Override
          public boolean onRenderProcessGone(WebView v, RenderProcessGoneDetail detail) {
            Log.e(
                LaufeyHost.TAG,
                "renderer of window " + id + " gone (crash: " + detail.didCrash() + ")");
            if (v == view) {
              recreate();
            }
            return true;
          }
        });
    created.setWebChromeClient(
        new WebChromeClient() {
          @Override
          public boolean onConsoleMessage(ConsoleMessage message) {
            Log.i("laufey-web", message.message());
            return true;
          }
        });
    created.addOnLayoutChangeListener(this::onLayout);
    return created;
  }

  private void recreate() {
    WebView dead = view;
    ViewParent parent = dead.getParent();
    if (parent instanceof ViewGroup) {
      ((ViewGroup) parent).removeView(dead);
    }
    dead.destroy();
    listening = false;
    script = null;
    view = createView();
    if (!origins.isEmpty() && bridgeSupported()) {
      allowOrigins();
    }
    if (host != null) {
      host.setContentView(view);
    }
    if (lastUrl != null) {
      view.loadUrl(lastUrl);
    }
  }

  private void onLayout(
      View v, int left, int top, int right, int bottom, int l, int t, int r, int b) {
    float density = v.getResources().getDisplayMetrics().density;
    int w = Math.round((right - left) / density);
    int h = Math.round((bottom - top) / density);
    if (w != width || h != height) {
      width = w;
      height = h;
      LaufeyHost.nativeOnSize(id, w, h);
    }
  }

  void navigate(String url) {
    Uri uri = Uri.parse(url);
    String scheme = uri.getScheme();
    if (("http".equals(scheme) || "https".equals(scheme)) && uri.getHost() != null) {
      String origin =
          scheme + "://" + uri.getHost() + (uri.getPort() == -1 ? "" : ":" + uri.getPort());
      if (origins.add(origin)) {
        if (!bridgeSupported()) {
          Log.e(
              LaufeyHost.TAG,
              "WebView lacks"
                  + (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)
                      ? ""
                      : " WEB_MESSAGE_LISTENER")
                  + (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
                      ? ""
                      : " DOCUMENT_START_SCRIPT"));
          view.loadDataWithBaseURL(null, UPDATE_PAGE, "text/html", "utf-8", null);
          return;
        }
        allowOrigins();
      }
    }
    view.loadUrl(url);
  }

  private void allowOrigins() {
    if (listening) {
      WebViewCompat.removeWebMessageListener(view, BRIDGE);
    }
    WebViewCompat.addWebMessageListener(
        view,
        BRIDGE,
        origins,
        (v, message, sourceOrigin, isMainFrame, replyProxy) -> {
          String data = message.getData();
          if (isMainFrame && data != null) {
            LaufeyHost.nativeOnMessage(id, data);
          }
        });
    listening = true;
    if (script != null) {
      script.remove();
    }
    script = WebViewCompat.addDocumentStartJavaScript(view, initScript, origins);
  }

  void detachView() {
    ViewParent parent = view.getParent();
    if (parent instanceof ViewGroup) {
      ((ViewGroup) parent).removeView(view);
    }
    context.setBaseContext(LaufeyHost.app);
  }

  void destroy() {
    detachView();
    view.destroy();
  }
}
