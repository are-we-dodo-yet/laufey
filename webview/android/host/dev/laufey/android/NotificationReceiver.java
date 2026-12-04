package dev.laufey.android;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

public final class NotificationReceiver extends BroadcastReceiver {
  @Override
  public void onReceive(Context context, Intent intent) {
    int key = intent.getIntExtra(Notifications.EXTRA_KEY, 0);
    if (key != 0 && LaufeyHost.app != null) {
      Notifications.dismissed(key);
    }
  }
}
