package dev.laufey.android;

import android.content.Intent;
import android.os.Bundle;

public final class WindowActivity extends HostActivity {
  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    if (LaufeyHost.app == null) {
      startActivity(new Intent(this, LauncherActivity.class));
      finishAndRemoveTask();
      return;
    }
    LaufeyWindow target =
        LaufeyHost.windows.get(getIntent().getIntExtra(LaufeyHost.EXTRA_WINDOW, 0));
    if (target == null || target.host != null) {
      finishAndRemoveTask();
      return;
    }
    attach(target);
  }
}
