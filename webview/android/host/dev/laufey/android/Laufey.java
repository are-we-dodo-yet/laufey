package dev.laufey.android;

public final class Laufey {
  static {
    System.loadLibrary("laufey_webview");
  }

  private Laufey() {}

  public static native int apiVersion();
}
