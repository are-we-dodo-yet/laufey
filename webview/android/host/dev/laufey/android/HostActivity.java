package dev.laufey.android;

import android.app.Activity;
import android.app.ActivityManager;
import android.os.Build;
import android.os.Bundle;
import android.window.OnBackInvokedDispatcher;

abstract class HostActivity extends Activity {
  LaufeyWindow window;

  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    if (Build.VERSION.SDK_INT >= 33) {
      getOnBackInvokedDispatcher()
          .registerOnBackInvokedCallback(
              OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::handleBack);
    }
  }

  void attach(LaufeyWindow target) {
    target.detachView();
    target.context.setBaseContext(this);
    target.host = this;
    window = target;
    setContentView(target.view);
    applyTitle();
    LaufeyHost.nativeOnVisibility(target.id, true);
  }

  void detach() {
    LaufeyWindow target = window;
    if (target == null) {
      return;
    }
    window = null;
    target.host = null;
    target.detachView();
    LaufeyHost.nativeOnVisibility(target.id, false);
  }

  @SuppressWarnings("deprecation")
  void applyTitle() {
    if (window == null) {
      return;
    }
    setTitle(window.title);
    setTaskDescription(new ActivityManager.TaskDescription(window.title));
  }

  void handleBack() {
    LaufeyWindow target = window;
    if (target == null) {
      finishAndRemoveTask();
      return;
    }
    if (target.view.canGoBack()) {
      target.view.goBack();
      return;
    }
    if (LaufeyHost.nativeOnBack(target.id)) {
      LaufeyHost.closeWindow(target.id);
    }
  }

  @Override
  @SuppressWarnings("deprecation")
  public void onBackPressed() {
    handleBack();
  }

  @Override
  protected void onResume() {
    super.onResume();
    LaufeyHost.onResumed(this);
  }

  @Override
  protected void onPause() {
    LaufeyHost.onPaused(this);
    super.onPause();
  }

  @Override
  public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
    super.onRequestPermissionsResult(code, permissions, results);
    Notifications.onPermissionResult(code);
  }

  @Override
  protected void onDestroy() {
    LaufeyWindow target = window;
    if (target != null) {
      detach();
      if (isFinishing()) {
        LaufeyHost.windowClosedByUser(target);
      }
    }
    super.onDestroy();
  }
}
