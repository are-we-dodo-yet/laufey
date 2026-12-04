package dev.laufey.android;

import android.os.Bundle;

public final class LauncherActivity extends HostActivity {
  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    LaufeyHost.ensureStarted(this);
    LaufeyHost.launcher = this;
    LaufeyWindow pending = LaufeyHost.firstAdoptable();
    if (pending != null) {
      attach(pending);
    } else if (LaufeyHost.windows.size() > 0 && LaufeyHost.focusAny()) {
      finish();
    }
  }

  @Override
  protected void onDestroy() {
    if (LaufeyHost.launcher == this) {
      LaufeyHost.launcher = null;
    }
    super.onDestroy();
  }
}
