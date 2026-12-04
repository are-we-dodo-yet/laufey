package dev.laufey.android;

import android.app.Activity;
import android.app.ActivityManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.util.SparseArray;
import android.webkit.WebView;
import java.io.File;
import java.util.ArrayList;
import java.util.List;

public final class LaufeyHost {
  static final String TAG = "laufey";
  static final String EXTRA_WINDOW = "dev.laufey.window";
  static final String EXTRA_ENV = "dev.laufey.env";
  static final String META_RUNTIME = "dev.laufey.runtime";

  static Context app;
  static Handler main;
  static boolean debuggable;
  static LauncherActivity launcher;
  static Activity foreground;
  static final SparseArray<LaufeyWindow> windows = new SparseArray<>();

  private static boolean started;
  private static final List<Integer> pendingShow = new ArrayList<>();

  private LaufeyHost() {}

  static void ensureStarted(Activity activity) {
    if (started) {
      return;
    }
    started = true;
    app = activity.getApplicationContext();
    main = new Handler(Looper.getMainLooper());
    debuggable = (app.getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
    if (debuggable) {
      WebView.setWebContentsDebuggingEnabled(true);
    }
    System.loadLibrary("laufey_webview");
    List<String> env = new ArrayList<>();
    env.add("HOME=" + app.getFilesDir().getAbsolutePath());
    File tmp = new File(app.getCacheDir(), "tmp");
    if (!tmp.isDirectory() && !tmp.mkdirs()) {
      Log.w(TAG, "cannot create " + tmp);
    }
    env.add("TMPDIR=" + tmp.getAbsolutePath());
    String[] extra = debuggable ? activity.getIntent().getStringArrayExtra(EXTRA_ENV) : null;
    if (extra != null) {
      for (String entry : extra) {
        env.add(entry);
      }
    }
    String runtime = runtimeLibrary();
    if (!nativeStart(app, runtime, env.toArray(new String[0]))) {
      Log.e(TAG, "runtime " + runtime + " failed to start");
    }
  }

  @SuppressWarnings("deprecation")
  private static String runtimeLibrary() {
    try {
      Bundle meta =
          app.getPackageManager()
              .getApplicationInfo(app.getPackageName(), PackageManager.GET_META_DATA)
              .metaData;
      String name = meta == null ? null : meta.getString(META_RUNTIME);
      if (name != null) {
        return name;
      }
    } catch (PackageManager.NameNotFoundException e) {
      Log.e(TAG, "no application info", e);
    }
    return "libruntime.so";
  }

  static void onResumed(Activity activity) {
    foreground = activity;
    if (pendingShow.isEmpty()) {
      return;
    }
    List<Integer> ids = new ArrayList<>(pendingShow);
    pendingShow.clear();
    for (int id : ids) {
      showWindow(id);
    }
  }

  static void onPaused(Activity activity) {
    if (foreground == activity) {
      foreground = null;
    }
  }

  static void createWindow(int id, String initScript) {
    windows.put(id, new LaufeyWindow(id, initScript));
  }

  static void showWindow(int id) {
    LaufeyWindow window = windows.get(id);
    if (window == null) {
      return;
    }
    window.wantVisible = true;
    if (window.host != null) {
      return;
    }
    if (launcher != null && launcher.window == null) {
      launcher.attach(window);
      return;
    }
    if (foreground == null) {
      if (!pendingShow.contains(id)) {
        pendingShow.add(id);
      }
      return;
    }
    Intent intent =
        new Intent(app, WindowActivity.class)
            .putExtra(EXTRA_WINDOW, id)
            .addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK
                    | Intent.FLAG_ACTIVITY_NEW_DOCUMENT
                    | Intent.FLAG_ACTIVITY_MULTIPLE_TASK);
    foreground.startActivity(intent);
  }

  static void hideWindow(int id) {
    LaufeyWindow window = windows.get(id);
    if (window == null) {
      return;
    }
    window.wantVisible = false;
    pendingShow.remove(Integer.valueOf(id));
    HostActivity host = window.host;
    if (host != null) {
      host.detach();
      host.finishAndRemoveTask();
    }
  }

  static void focusWindow(int id) {
    LaufeyWindow window = windows.get(id);
    if (window == null || window.host == null) {
      return;
    }
    int task = window.host.getTaskId();
    ActivityManager manager = app.getSystemService(ActivityManager.class);
    for (ActivityManager.AppTask appTask : manager.getAppTasks()) {
      if (appTask.getTaskInfo().taskId == task) {
        appTask.moveToFront();
        return;
      }
    }
  }

  static LaufeyWindow firstAdoptable() {
    for (int i = 0; i < windows.size(); i++) {
      LaufeyWindow window = windows.valueAt(i);
      if (window.wantVisible && window.host == null) {
        return window;
      }
    }
    return null;
  }

  static boolean focusAny() {
    for (int i = 0; i < windows.size(); i++) {
      LaufeyWindow window = windows.valueAt(i);
      if (window.host != null) {
        focusWindow(window.id);
        return true;
      }
    }
    return false;
  }

  static void closeWindow(int id) {
    LaufeyWindow window = windows.get(id);
    if (window == null) {
      return;
    }
    windows.remove(id);
    pendingShow.remove(Integer.valueOf(id));
    HostActivity host = window.host;
    if (host != null) {
      host.detach();
      host.finishAndRemoveTask();
    }
    window.destroy();
    nativeOnWindowClosed(id);
  }

  static void windowClosedByUser(LaufeyWindow window) {
    if (windows.get(window.id) != window) {
      return;
    }
    windows.remove(window.id);
    window.destroy();
    nativeOnWindowClosed(window.id);
  }

  static void navigate(int id, String url) {
    LaufeyWindow window = windows.get(id);
    if (window != null) {
      window.navigate(url);
    }
  }

  static void evaluate(int id, String script, long token) {
    LaufeyWindow window = windows.get(id);
    if (window == null) {
      if (token != 0) {
        nativeJsResult(token, null);
      }
      return;
    }
    window.view.evaluateJavascript(
        script, token == 0 ? null : value -> nativeJsResult(token, value));
  }

  static void setTitle(int id, String title) {
    LaufeyWindow window = windows.get(id);
    if (window == null) {
      return;
    }
    window.title = title;
    if (window.host != null) {
      window.host.applyTitle();
    }
  }

  static void quit() {
    for (int i = windows.size() - 1; i >= 0; i--) {
      HostActivity host = windows.valueAt(i).host;
      if (host != null) {
        host.finishAndRemoveTask();
      }
    }
    if (launcher != null) {
      launcher.finishAndRemoveTask();
    }
  }

  static void openExternal(String url) {
    Intent intent =
        new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    try {
      app.startActivity(intent);
    } catch (RuntimeException e) {
      Log.w(TAG, "cannot open " + url, e);
    }
  }

  static native boolean nativeStart(Context context, String runtime, String[] env);

  static native void nativeOnMessage(int window, String json);

  static native void nativeOnPageLoad(int window);

  static native void nativeOnSize(int window, int width, int height);

  static native void nativeOnVisibility(int window, boolean visible);

  static native boolean nativeOnBack(int window);

  static native void nativeOnWindowClosed(int window);

  static native void nativeJsResult(long token, String json);
}
