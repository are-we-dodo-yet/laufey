package dev.laufey.android;

import android.content.Intent;
import android.os.Bundle;

public final class LauncherActivity extends HostActivity {
  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    LaufeyHost.ensureStarted(this);
    LaufeyHost.launcher = this;
    int notification = takeNotification(getIntent());
    LaufeyWindow pending = LaufeyHost.firstAdoptable();
    if (pending != null) {
      attach(pending);
    } else if (LaufeyHost.windows.size() > 0 && LaufeyHost.focusAny()) {
      finish();
    }
    if (notification != 0) {
      Notifications.clicked(notification);
    }
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    setIntent(intent);
    int notification = takeNotification(intent);
    if (notification == 0) {
      return;
    }
    Notifications.clicked(notification);
    if (window == null && LaufeyHost.focusAny()) {
      finish();
    }
  }

  private static int takeNotification(Intent intent) {
    int notification = intent.getIntExtra(Notifications.EXTRA_KEY, 0);
    intent.removeExtra(Notifications.EXTRA_KEY);
    return notification;
  }

  @Override
  protected void onDestroy() {
    if (LaufeyHost.launcher == this) {
      LaufeyHost.launcher = null;
    }
    super.onDestroy();
  }
}
