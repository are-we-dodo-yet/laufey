package dev.laufey.android;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.util.SparseArray;
import java.util.HashMap;
import java.util.Map;

public final class Notifications {
  static final String EXTRA_KEY = "dev.laufey.notification";

  private static final int SHOWN = 0;
  private static final int CLICKED = 1;
  private static final int CLOSED = 2;
  private static final int DISMISSED = 3;
  private static final int ERROR = 4;

  private static final int GRANTED = 0;
  private static final int DENIED = 1;
  private static final int PROMPT = 2;

  private static final String CHANNEL = "laufey";
  private static final String CHANNEL_SILENT = "laufey.silent";
  private static final String PERMISSION = "android.permission.POST_NOTIFICATIONS";
  private static final String PREFS = "dev.laufey";
  private static final String PREF_ASKED = "asked.notifications";

  private static final Handler main = new Handler(Looper.getMainLooper());
  private static final Map<Integer, String> live = new HashMap<>();
  private static final Map<String, Integer> byTag = new HashMap<>();
  private static final SparseArray<Long> requests = new SparseArray<>();
  private static int nextRequest = 1;

  private Notifications() {}

  public static void show(
      int key,
      String title,
      String body,
      String tag,
      boolean silent,
      boolean ongoing,
      byte[] icon) {
    main.post(() -> post(key, title, body, tag, silent, ongoing, icon));
  }

  public static void close(int key) {
    main.post(() -> cancel(key));
  }

  public static void permission(boolean request, long token) {
    main.post(() -> resolve(request, token));
  }

  static void clicked(int key) {
    if (forget(key) == null) {
      return;
    }
    nativeEvent(key, CLICKED, null);
    nativeEvent(key, DISMISSED, null);
  }

  static void dismissed(int key) {
    if (forget(key) != null) {
      nativeEvent(key, DISMISSED, null);
    }
  }

  static void onPermissionResult(int code) {
    Long token = requests.get(code);
    if (token == null) {
      return;
    }
    requests.remove(code);
    nativePermission(token, status());
  }

  private static void post(
      int key,
      String title,
      String body,
      String tag,
      boolean silent,
      boolean ongoing,
      byte[] icon) {
    Context app = LaufeyHost.app;
    NotificationManager manager = app.getSystemService(NotificationManager.class);
    if (!manager.areNotificationsEnabled()) {
      nativeEvent(key, ERROR, "notifications are disabled for this app");
      return;
    }
    try {
      String channel = silent ? CHANNEL_SILENT : CHANNEL;
      if (manager.getNotificationChannel(channel) == null) {
        manager.createNotificationChannel(
            new NotificationChannel(
                channel,
                silent ? "Silent notifications" : "Notifications",
                silent
                    ? NotificationManager.IMPORTANCE_LOW
                    : NotificationManager.IMPORTANCE_DEFAULT));
      }
      Intent click =
          new Intent(app, LauncherActivity.class)
              .putExtra(EXTRA_KEY, key)
              .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
      Intent dismiss = new Intent(app, NotificationReceiver.class).putExtra(EXTRA_KEY, key);
      int flags = PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT;
      int small = app.getApplicationInfo().icon;
      Notification.Builder builder =
          new Notification.Builder(app, channel)
              .setSmallIcon(small != 0 ? small : android.R.drawable.ic_dialog_info)
              .setContentTitle(title)
              .setContentText(body.isEmpty() ? null : body)
              .setAutoCancel(true)
              .setOngoing(ongoing)
              .setContentIntent(PendingIntent.getActivity(app, key, click, flags))
              .setDeleteIntent(PendingIntent.getBroadcast(app, key, dismiss, flags));
      if (icon != null) {
        Bitmap bitmap = BitmapFactory.decodeByteArray(icon, 0, icon.length);
        if (bitmap != null) {
          builder.setLargeIcon(bitmap);
        }
      }
      Notification notification = builder.build();
      if (tag.isEmpty()) {
        manager.notify(key, notification);
      } else {
        Integer replaced = byTag.put(tag, key);
        if (replaced != null && live.remove(replaced) != null) {
          nativeEvent(replaced, CLOSED, null);
        }
        manager.notify(tag, 0, notification);
      }
      live.put(key, tag);
      nativeEvent(key, SHOWN, null);
    } catch (RuntimeException e) {
      Log.w(LaufeyHost.TAG, "notification " + key + " failed", e);
      nativeEvent(key, ERROR, String.valueOf(e.getMessage()));
    }
  }

  private static void cancel(int key) {
    String tag = forget(key);
    if (tag == null) {
      return;
    }
    NotificationManager manager = LaufeyHost.app.getSystemService(NotificationManager.class);
    if (tag.isEmpty()) {
      manager.cancel(key);
    } else {
      manager.cancel(tag, 0);
    }
  }

  private static String forget(int key) {
    String tag = live.remove(key);
    if (tag != null && !tag.isEmpty() && Integer.valueOf(key).equals(byTag.get(tag))) {
      byTag.remove(tag);
    }
    return tag;
  }

  private static void resolve(boolean request, long token) {
    int status = status();
    Activity activity = LaufeyHost.foreground;
    if (!request || status != PROMPT || activity == null) {
      nativePermission(token, status);
      return;
    }
    int code = nextRequest++ & 0xffff;
    requests.put(code, token);
    prefs().edit().putBoolean(PREF_ASKED, true).apply();
    activity.requestPermissions(new String[] {PERMISSION}, code);
  }

  private static int status() {
    Context app = LaufeyHost.app;
    if (Build.VERSION.SDK_INT < 33) {
      return app.getSystemService(NotificationManager.class).areNotificationsEnabled()
          ? GRANTED
          : DENIED;
    }
    if (app.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED) {
      return GRANTED;
    }
    if (!prefs().getBoolean(PREF_ASKED, false)) {
      return PROMPT;
    }
    Activity activity = LaufeyHost.foreground;
    if (activity != null && activity.shouldShowRequestPermissionRationale(PERMISSION)) {
      return PROMPT;
    }
    return DENIED;
  }

  private static SharedPreferences prefs() {
    return LaufeyHost.app.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
  }

  static native void nativeEvent(int key, int event, String detail);

  static native void nativePermission(long token, int status);
}
