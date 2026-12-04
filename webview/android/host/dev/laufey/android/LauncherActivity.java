package dev.laufey.android;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.webkit.WebView;
import android.webkit.WebViewClient;

public final class LauncherActivity extends Activity {
  static final String TAG = "laufey";

  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    Log.i(TAG, "native api " + Laufey.apiVersion());
    WebView view = new WebView(this);
    view.setWebViewClient(
        new WebViewClient() {
          @Override
          public void onPageFinished(WebView v, String url) {
            Log.i(TAG, "page finished " + v.getTitle());
          }
        });
    setContentView(view);
    view.loadDataWithBaseURL(
        null,
        "<!doctype html><title>laufey-smoke</title><h1>laufey</h1>",
        "text/html",
        "utf-8",
        null);
  }
}
