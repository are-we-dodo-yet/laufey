use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use laufey::{
  CloseReason, Notification, NotificationEvent, PermissionKind,
  PermissionStatus, Value, Window,
};

use super::{check, na, wait_for};

const NOTE_SECTION: &str = "laufeye2e";
const NOTE_PAYLOAD: &[u8] = b"laufey e2e payload";

extern "C" {
  fn gettid() -> i32;
  fn getpid() -> i32;
}

type Events = Arc<Mutex<Vec<NotificationEvent>>>;

pub(crate) async fn run(win: &Window) {
  check("runtime runs off the Android main thread", unsafe {
    gettid() != getpid()
  });
  match laufey::runtime_path() {
    Some(path) => check(
      &format!("runtime is mapped from the APK ({})", path.display()),
      path.to_string_lossy().contains(".apk!/lib/"),
    ),
    None => check("runtime_path is reported", false),
  }
  match libsui::find_section_in_current_image(NOTE_SECTION) {
    Ok(Some(bytes)) => check(
      "payload note is read from the mapped runtime",
      bytes == NOTE_PAYLOAD,
    ),
    Ok(None) => na("payload note (runtime packaged without one)"),
    Err(e) => check(&format!("payload note lookup ({e})"), false),
  }
  let granted = permission().await == Some(PermissionStatus::Granted);
  if granted {
    notifications().await;
  } else {
    na("notifications (permission not granted)");
  }
  if std::env::var_os("LAUFEY_E2E_DRIVER").is_none() {
    na("driver-stepped checks (no adb driver)");
    return;
  }
  title(win).await;
  if granted {
    notification_tap().await;
    notification_swipe().await;
  }
  second_window().await;
  rotation(win).await;
  back(win).await;
}

async fn step(name: &str) -> bool {
  let Some(home) = std::env::var_os("HOME") else {
    return false;
  };
  let ack = PathBuf::from(home).join(format!("e2e-ack-{name}"));
  eprintln!("[e2e] WAIT {name}");
  let acked = wait_for(|| ack.exists(), 600, 100).await;
  let _ = std::fs::remove_file(&ack);
  if !acked {
    check(&format!("driver acknowledged step {name}"), false);
  }
  acked
}

async fn permission() -> Option<PermissionStatus> {
  let (tx, rx) = tokio::sync::oneshot::channel();
  laufey::query_permission(PermissionKind::Notifications, move |status| {
    let _ = tx.send(status);
  });
  tokio::time::timeout(Duration::from_secs(10), rx)
    .await
    .ok()?
    .ok()
}

async fn eval(win: &Window, script: &str) -> Option<Value> {
  let (tx, rx) = tokio::sync::oneshot::channel();
  win.execute_js(
    script,
    Some(move |result: Result<Value, Value>| {
      let _ = tx.send(result);
    }),
  );
  tokio::time::timeout(Duration::from_secs(10), rx)
    .await
    .ok()?
    .ok()?
    .ok()
}

fn is_number(value: Option<Value>, expected: i32) -> bool {
  match value {
    Some(Value::Int(v)) => v == expected,
    Some(Value::Double(v)) => v == f64::from(expected),
    _ => false,
  }
}

fn recorder() -> (Events, impl Fn(NotificationEvent) + Send + Sync + 'static) {
  let events: Events = Arc::default();
  let sink = events.clone();
  (events, move |event| sink.lock().unwrap().push(event))
}

async fn saw(events: &Events, wanted: fn(&NotificationEvent) -> bool) -> bool {
  wait_for(|| events.lock().unwrap().iter().any(wanted), 100, 100).await
}

fn shown(event: &NotificationEvent) -> bool {
  matches!(event, NotificationEvent::Shown)
}

fn closed_by_app(event: &NotificationEvent) -> bool {
  matches!(event, NotificationEvent::Closed(CloseReason::Closed))
}

async fn notifications() {
  let (first, on_first) = recorder();
  let _first = Notification::new("laufey e2e")
    .body("first")
    .tag("e2e")
    .on_event(on_first);
  check("notification shows", saw(&first, shown).await);
  let (second, on_second) = recorder();
  let replacement = Notification::new("laufey e2e")
    .body("second")
    .tag("e2e")
    .on_event(on_second);
  check("same-tag notification shows", saw(&second, shown).await);
  check(
    "same tag replaces the first (Closed(Closed))",
    saw(&first, closed_by_app).await,
  );
  replacement.close();
  check(
    "close() delivers Closed(Closed)",
    saw(&second, closed_by_app).await,
  );
  tokio::time::sleep(Duration::from_millis(500)).await;
  let delivered = second.lock().unwrap().len();
  check(
    &format!("nothing is delivered after Closed ({delivered} events)"),
    delivered == 2,
  );
}

async fn title(win: &Window) {
  win.set_title("laufey-e2e-title");
  step("title").await;
}

async fn notification_tap() {
  let (events, on_event) = recorder();
  let _tap = Notification::new("laufey e2e tap")
    .body("tap me")
    .on_event(on_event);
  if !saw(&events, shown).await {
    check("tap notification shows", false);
    return;
  }
  if !step("tap").await {
    return;
  }
  check(
    "tapping the notification delivers Clicked",
    saw(&events, |e| matches!(e, NotificationEvent::Clicked)).await,
  );
  check(
    "tapping closes it (Closed(Dismissed))",
    saw(&events, |e| {
      matches!(e, NotificationEvent::Closed(CloseReason::Dismissed))
    })
    .await,
  );
}

async fn notification_swipe() {
  let (events, on_event) = recorder();
  let _swipe = Notification::new("laufey e2e swipe")
    .body("swipe me away")
    .on_event(on_event);
  if !saw(&events, shown).await {
    check("swipe notification shows", false);
    return;
  }
  if !step("swipe").await {
    return;
  }
  check(
    "swiping it away delivers Closed(Dismissed)",
    saw(&events, |e| {
      matches!(e, NotificationEvent::Closed(CloseReason::Dismissed))
    })
    .await,
  );
  check(
    "swiping it away is not a click",
    !events
      .lock()
      .unwrap()
      .iter()
      .any(|e| matches!(e, NotificationEvent::Clicked)),
  );
}

async fn second_window() {
  let loaded = Arc::new(AtomicBool::new(false));
  let flag = loaded.clone();
  let second = Window::new(400, 300)
    .title("native-e2e-second")
    .on_page_load(move |_| flag.store(true, Ordering::SeqCst))
    .load("data:text/html,<!doctype html><title>second</title>");
  check(
    "second window becomes visible in its own task",
    wait_for(|| second.get_visible(), 100, 100).await,
  );
  wait_for(|| loaded.load(Ordering::SeqCst), 100, 100).await;
  eval(&second, "window.__e2e = 7").await;
  if !step("two-windows").await {
    return;
  }
  second.hide();
  check(
    "hide -> get_visible false",
    wait_for(|| !second.get_visible(), 100, 100).await,
  );
  if !step("second-hidden").await {
    return;
  }
  second.show();
  check(
    "show after hide -> visible again",
    wait_for(|| second.get_visible(), 100, 100).await,
  );
  check(
    "page state survives hide and show",
    is_number(eval(&second, "window.__e2e").await, 7),
  );
  second.close();
  check(
    "close removes the second window",
    wait_for(|| second.get_size() == (0, 0), 100, 100).await,
  );
}

async fn rotation(win: &Window) {
  win.focus();
  eval(win, "window.__e2e = 42").await;
  let (w, h) = win.get_size();
  let landscape = w > h;
  if !step("rotate").await {
    return;
  }
  check(
    "rotation flips the window's orientation",
    wait_for(
      || {
        let (nw, nh) = win.get_size();
        nw != 0 && (nw > nh) != landscape
      },
      100,
      100,
    )
    .await,
  );
  check(
    "the same window keeps its page across rotation",
    is_number(eval(win, "window.__e2e").await, 42),
  );
  step("rotate-back").await;
}

async fn back(win: &Window) {
  let requested = Arc::new(AtomicU32::new(0));
  let seen = requested.clone();
  let _ = Window::from_id(win.id()).on_close_requested(move |event| {
    seen.store(event.window_id, Ordering::SeqCst);
  });
  if !step("back").await {
    return;
  }
  check(
    "back at the history root requests close",
    wait_for(|| requested.load(Ordering::SeqCst) == win.id(), 100, 100).await,
  );
  check(
    "a deferred close keeps the window open",
    win.get_visible() && win.get_size().0 != 0,
  );
}
