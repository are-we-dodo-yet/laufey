use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use zbus::message::Header;
use zbus::{Connection, OwnedVariant};

use super::{escape_markup, image_data, CALL_TIMEOUT};
use crate::{CloseReason, Notification, NotificationEvent, NotificationHandle};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const WAIT: Duration = Duration::from_secs(5);

const BUS_CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

type ImageData = (i32, i32, i32, bool, i32, i32, Vec<u8>);

#[derive(Debug)]
struct NotifyCall {
  sender: String,
  id: u32,
  app_name: String,
  replaces_id: u32,
  summary: String,
  body: String,
  actions: Vec<String>,
  hints: HashMap<String, OwnedVariant>,
  expire_timeout: i32,
}

#[derive(Debug)]
enum Call {
  Notify(NotifyCall),
  Close(u32),
}

struct Fake {
  calls: Mutex<Sender<Call>>,
  next_id: AtomicU32,
  hang: Arc<AtomicBool>,
  dismiss_before_replace: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Fake {
  #[allow(clippy::too_many_arguments)]
  async fn notify(
    &self,
    #[zbus(header)] header: Header<'_>,
    #[zbus(connection)] connection: &Connection,
    app_name: String,
    replaces_id: u32,
    _app_icon: String,
    summary: String,
    body: String,
    actions: Vec<String>,
    hints: HashMap<String, OwnedVariant>,
    expire_timeout: i32,
  ) -> u32 {
    if self.hang.load(Ordering::SeqCst) {
      std::future::pending::<()>().await;
    }
    let id = match replaces_id {
      0 => self.next_id.fetch_add(1, Ordering::SeqCst),
      id => id,
    };
    let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
    if replaces_id != 0 && self.dismiss_before_replace.load(Ordering::SeqCst) {
      let _ = connection
        .emit_signal(
          Some(sender.as_str()),
          PATH,
          NAME,
          "NotificationClosed",
          &(replaces_id, 2u32),
        )
        .await;
    }
    let _ = self.calls.lock().unwrap().send(Call::Notify(NotifyCall {
      sender,
      id,
      app_name,
      replaces_id,
      summary,
      body,
      actions,
      hints,
      expire_timeout,
    }));
    id
  }

  fn get_capabilities(&self) -> Vec<String> {
    ["actions", "body", "body-markup"]
      .map(String::from)
      .to_vec()
  }

  async fn close_notification(
    &self,
    #[zbus(header)] header: Header<'_>,
    #[zbus(connection)] connection: &Connection,
    id: u32,
  ) {
    let _ = self.calls.lock().unwrap().send(Call::Close(id));
    if let Some(sender) = header.sender() {
      let _ = connection
        .emit_signal(
          Some(sender.to_owned()),
          PATH,
          NAME,
          "NotificationClosed",
          &(id, 3u32),
        )
        .await;
    }
  }
}

struct Bus {
  daemon: Child,
  address: String,
}

impl Bus {
  fn start() -> Bus {
    let config = std::env::temp_dir().join(format!(
      "laufey-notification-test-bus-{}.conf",
      std::process::id()
    ));
    std::fs::write(&config, BUS_CONFIG).unwrap();
    let mut daemon = Command::new("dbus-daemon")
      .arg(format!("--config-file={}", config.display()))
      .args(["--nofork", "--print-address=1"])
      .stdout(Stdio::piped())
      .spawn()
      .expect("dbus-daemon must be on PATH to run notification tests");
    let mut address = String::new();
    BufReader::new(daemon.stdout.take().unwrap())
      .read_line(&mut address)
      .unwrap();
    let bus = Bus {
      daemon,
      address: address.trim().to_owned(),
    };
    std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &bus.address);
    bus
  }

  fn connect(&self) -> Connection {
    zbus::block_on(
      zbus::connection::Builder::address(self.address.as_str()).build(),
    )
    .unwrap()
  }

  fn stop(&mut self) {
    let _ = self.daemon.kill();
    let _ = self.daemon.wait();
  }
}

impl Drop for Bus {
  fn drop(&mut self) {
    self.stop();
  }
}

struct Server {
  connection: Connection,
  calls: Receiver<Call>,
  hang: Arc<AtomicBool>,
  dismiss_before_replace: Arc<AtomicBool>,
}

impl Server {
  fn start(bus: &Bus) -> Server {
    let (calls_tx, calls) = channel();
    let hang = Arc::new(AtomicBool::new(false));
    let dismiss_before_replace = Arc::new(AtomicBool::new(false));
    let connection = zbus::block_on(
      zbus::connection::Builder::address(bus.address.as_str())
        .name(NAME)
        .serve_at(
          PATH,
          Fake {
            calls: Mutex::new(calls_tx),
            next_id: AtomicU32::new(1),
            hang: hang.clone(),
            dismiss_before_replace: dismiss_before_replace.clone(),
          },
        )
        .build(),
    )
    .unwrap();
    Server {
      connection,
      calls,
      hang,
      dismiss_before_replace,
    }
  }

  fn notify(&self) -> NotifyCall {
    match self.calls.recv_timeout(WAIT).expect("Notify call") {
      Call::Notify(call) => call,
      other => panic!("expected Notify, got {other:?}"),
    }
  }

  fn closed_by_app(&self) -> u32 {
    match self
      .calls
      .recv_timeout(WAIT)
      .expect("CloseNotification call")
    {
      Call::Close(id) => id,
      other => panic!("expected CloseNotification, got {other:?}"),
    }
  }

  fn idle(&self) {
    if let Ok(call) = self.calls.recv_timeout(Duration::from_millis(300)) {
      panic!("unexpected call {call:?}");
    }
  }

  fn action_invoked(&self, destination: &str, id: u32, action: &str) {
    emit_signal(
      &self.connection,
      Some(destination),
      "ActionInvoked",
      &(id, action),
    );
  }

  fn notification_closed(
    &self,
    destination: Option<&str>,
    id: u32,
    reason: u32,
  ) {
    emit_signal(
      &self.connection,
      destination,
      "NotificationClosed",
      &(id, reason),
    );
  }
}

fn emit_signal<B>(
  connection: &Connection,
  destination: Option<&str>,
  name: &str,
  body: &B,
) where
  B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
{
  zbus::block_on(connection.emit_signal(destination, PATH, NAME, name, body))
    .unwrap();
}

struct Context {
  server: Option<Server>,
  bus: Bus,
  _serial: MutexGuard<'static, ()>,
}

fn context(with_server: bool) -> Context {
  static SERIAL: Mutex<()> = Mutex::new(());
  let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
  std::env::set_var("LAUFEY_APP_NAME", "Laufey Test");
  std::env::set_var("LAUFEY_APP_ID", "dev.laufey.test");
  let bus = Bus::start();
  let server = with_server.then(|| Server::start(&bus));
  Context {
    server,
    bus,
    _serial: serial,
  }
}

impl Context {
  fn server(&self) -> &Server {
    self.server.as_ref().unwrap()
  }
}

fn show(
  notification: Notification,
) -> (NotificationHandle, Receiver<NotificationEvent>) {
  let (tx, rx) = channel();
  let tx = Mutex::new(tx);
  let handle = notification.on_event(move |event| {
    let _ = tx.lock().unwrap().send(event);
  });
  assert_ne!(handle.id(), 0);
  (handle, rx)
}

fn next(events: &Receiver<NotificationEvent>) -> NotificationEvent {
  events.recv_timeout(WAIT).expect("notification event")
}

fn quiet(events: &Receiver<NotificationEvent>) {
  if let Ok(event) = events.recv_timeout(Duration::from_millis(300)) {
    panic!("unexpected event {event:?}");
  }
}

fn encode_png(width: u32, color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
  let channels = match color {
    png::ColorType::Rgba => 4,
    png::ColorType::Rgb => 3,
    png::ColorType::GrayscaleAlpha => 2,
    _ => 1,
  };
  let height = pixels.len() as u32 / width / channels;
  let mut png = Vec::new();
  let mut encoder = png::Encoder::new(&mut png, width, height);
  encoder.set_color(color);
  encoder.set_depth(png::BitDepth::Eight);
  let mut writer = encoder.write_header().unwrap();
  writer.write_image_data(pixels).unwrap();
  writer.finish().unwrap();
  png
}

#[test]
fn escapes_body_markup() {
  assert_eq!(
    escape_markup(r#"<b>a</b> & 'b' "c""#),
    "&lt;b&gt;a&lt;/b&gt; &amp; &apos;b&apos; &quot;c&quot;"
  );
}

#[test]
fn image_data_is_rgba() {
  let rgb = encode_png(2, png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]);
  let image: ImageData = image_data(&rgb).unwrap().try_into().unwrap();
  assert_eq!(
    image,
    (2, 1, 8, true, 8, 4, vec![1, 2, 3, 255, 4, 5, 6, 255])
  );

  let gray = encode_png(1, png::ColorType::GrayscaleAlpha, &[7, 9, 8, 10]);
  let image: ImageData = image_data(&gray).unwrap().try_into().unwrap();
  assert_eq!(image, (1, 2, 4, true, 8, 4, vec![7, 7, 7, 9, 8, 8, 8, 10]));

  assert!(image_data(b"not a png").is_none());
}

#[test]
fn notify_carries_identity_markup_icon_and_actions() {
  let ctx = context(true);
  let icon = encode_png(1, png::ColorType::Rgba, &[255, 0, 0, 255]);
  let (_handle, events) = show(
    Notification::new("Build <done>")
      .body("a < b & \"c\"")
      .icon(icon)
      .silent(true)
      .require_interaction(true)
      .action("retry", "Retry"),
  );
  let mut call = ctx.server().notify();
  assert_eq!(call.app_name, "Laufey Test");
  assert_eq!(call.summary, "Build <done>");
  assert_eq!(call.body, "a &lt; b &amp; &quot;c&quot;");
  assert_eq!(call.actions, ["default", "", "retry", "Retry"]);
  assert_eq!(call.replaces_id, 0);
  assert_eq!(call.expire_timeout, 0);
  assert_eq!(
    String::try_from(call.hints.remove("desktop-entry").unwrap()).unwrap(),
    "dev.laufey.test"
  );
  assert!(bool::try_from(call.hints.remove("suppress-sound").unwrap()).unwrap());
  let image: ImageData =
    call.hints.remove("image-data").unwrap().try_into().unwrap();
  assert_eq!(image, (1, 1, 4, true, 8, 4, vec![255, 0, 0, 255]));
  assert!(matches!(next(&events), NotificationEvent::Shown));
  quiet(&events);
}

#[test]
fn click_reports_clicked_then_closes_notification() {
  let ctx = context(true);
  let (_handle, events) = show(Notification::new("click me"));
  let call = ctx.server().notify();
  assert!(matches!(next(&events), NotificationEvent::Shown));
  ctx
    .server()
    .action_invoked(&call.sender, call.id, "default");
  ctx
    .server()
    .notification_closed(Some(&call.sender), call.id, 2);
  assert!(matches!(next(&events), NotificationEvent::Clicked));
  assert!(matches!(
    next(&events),
    NotificationEvent::Closed(CloseReason::Dismissed)
  ));
  assert_eq!(ctx.server().closed_by_app(), call.id);
  quiet(&events);
}

#[test]
fn action_button_reports_action_id() {
  let ctx = context(true);
  let (_handle, events) =
    show(Notification::new("pick").action("retry", "Retry"));
  let call = ctx.server().notify();
  assert!(matches!(next(&events), NotificationEvent::Shown));
  ctx.server().action_invoked(&call.sender, call.id, "retry");
  match next(&events) {
    NotificationEvent::Action(action) => assert_eq!(action, "retry"),
    other => panic!("expected Action, got {other:?}"),
  }
  assert!(matches!(
    next(&events),
    NotificationEvent::Closed(CloseReason::Dismissed)
  ));
  assert_eq!(ctx.server().closed_by_app(), call.id);
  quiet(&events);
}

#[test]
fn server_close_reports_reason() {
  let ctx = context(true);
  let (_handle, events) = show(Notification::new("expiring"));
  let call = ctx.server().notify();
  assert!(matches!(next(&events), NotificationEvent::Shown));
  ctx.server().notification_closed(None, call.id, 1);
  assert!(matches!(
    next(&events),
    NotificationEvent::Closed(CloseReason::Expired)
  ));
  quiet(&events);
}

#[test]
fn broadcast_closes_reach_every_notification() {
  let ctx = context(true);
  let (_a, a_events) = show(Notification::new("a"));
  let a = ctx.server().notify();
  let (_b, b_events) = show(Notification::new("b"));
  let b = ctx.server().notify();
  assert!(matches!(next(&a_events), NotificationEvent::Shown));
  assert!(matches!(next(&b_events), NotificationEvent::Shown));
  ctx.server().notification_closed(None, b.id, 1);
  ctx.server().notification_closed(None, a.id, 2);
  assert!(matches!(
    next(&a_events),
    NotificationEvent::Closed(CloseReason::Dismissed)
  ));
  assert!(matches!(
    next(&b_events),
    NotificationEvent::Closed(CloseReason::Expired)
  ));
}

#[test]
fn signals_from_other_senders_are_ignored() {
  let ctx = context(true);
  let (_handle, events) = show(Notification::new("spoof target"));
  let call = ctx.server().notify();
  assert!(matches!(next(&events), NotificationEvent::Shown));
  let intruder = ctx.bus.connect();
  emit_signal(&intruder, None, "NotificationClosed", &(call.id, 2u32));
  emit_signal(&intruder, None, "ActionInvoked", &(call.id, "default"));
  quiet(&events);
}

#[test]
fn close_calls_close_notification() {
  let ctx = context(true);
  let (handle, events) = show(Notification::new("short lived"));
  handle.close();
  let call = ctx.server().notify();
  assert_eq!(ctx.server().closed_by_app(), call.id);
  assert!(matches!(next(&events), NotificationEvent::Shown));
  assert!(matches!(
    next(&events),
    NotificationEvent::Closed(CloseReason::Closed)
  ));
  quiet(&events);
}

#[test]
fn tag_replaces_previous_notification() {
  let ctx = context(true);
  let (_first, first_events) = show(Notification::new("one").tag("build"));
  let first = ctx.server().notify();
  let (_second, second_events) = show(Notification::new("two").tag("build"));
  let second = ctx.server().notify();
  assert_eq!(second.replaces_id, first.id);
  assert!(matches!(next(&first_events), NotificationEvent::Shown));
  assert!(matches!(
    next(&first_events),
    NotificationEvent::Closed(CloseReason::Closed)
  ));
  assert!(matches!(next(&second_events), NotificationEvent::Shown));
  ctx.server().idle();
  quiet(&first_events);
}

#[test]
fn close_of_replaced_notification_does_not_close_its_successor() {
  let ctx = context(true);
  ctx
    .server()
    .dismiss_before_replace
    .store(true, Ordering::SeqCst);
  let (_first, first_events) = show(Notification::new("one").tag("build"));
  let first = ctx.server().notify();
  assert!(matches!(next(&first_events), NotificationEvent::Shown));
  let (_second, second_events) = show(Notification::new("two").tag("build"));
  assert_eq!(ctx.server().notify().id, first.id);
  assert!(matches!(
    next(&first_events),
    NotificationEvent::Closed(CloseReason::Closed)
  ));
  assert!(matches!(next(&second_events), NotificationEvent::Shown));
  quiet(&second_events);
}

#[test]
fn missing_server_reports_error() {
  let _ctx = context(false);
  let (_handle, events) = show(Notification::new("nobody listens"));
  assert!(matches!(next(&events), NotificationEvent::Error(_)));
  quiet(&events);
}

#[test]
fn missing_bus_reports_error() {
  let mut ctx = context(true);
  ctx.bus.stop();
  std::env::set_var(
    "DBUS_SESSION_BUS_ADDRESS",
    "unix:path=/nonexistent/laufey-notification-test",
  );
  let (_handle, events) = show(Notification::new("no bus"));
  assert!(matches!(next(&events), NotificationEvent::Error(_)));
  quiet(&events);
}

#[test]
fn unresponsive_server_reports_error() {
  let ctx = context(true);
  ctx.server().hang.store(true, Ordering::SeqCst);
  let started = Instant::now();
  let (_handle, events) = show(Notification::new("stuck"));
  match events.recv_timeout(CALL_TIMEOUT + WAIT) {
    Ok(NotificationEvent::Error(_)) => {}
    other => panic!("expected Error, got {other:?}"),
  }
  assert!(started.elapsed() >= CALL_TIMEOUT);
}

#[test]
fn server_exit_closes_live_notifications() {
  let mut ctx = context(true);
  let (_handle, events) = show(Notification::new("orphan"));
  ctx.server().notify();
  assert!(matches!(next(&events), NotificationEvent::Shown));
  ctx.server = None;
  assert!(matches!(
    next(&events),
    NotificationEvent::Closed(CloseReason::Unknown)
  ));

  ctx.server = Some(Server::start(&ctx.bus));
  let (_handle, events) = show(Notification::new("new server"));
  assert_eq!(ctx.server().notify().summary, "new server");
  assert!(matches!(next(&events), NotificationEvent::Shown));
}

#[test]
fn bus_drop_closes_live_notifications_then_reconnects() {
  let mut ctx = context(true);
  let (_handle, events) = show(Notification::new("before"));
  ctx.server().notify();
  assert!(matches!(next(&events), NotificationEvent::Shown));
  ctx.bus.stop();
  assert!(matches!(
    next(&events),
    NotificationEvent::Closed(CloseReason::Unknown)
  ));

  ctx.bus = Bus::start();
  ctx.server = Some(Server::start(&ctx.bus));
  let (_handle, events) = show(Notification::new("after"));
  assert_eq!(ctx.server().notify().summary, "after");
  assert!(matches!(next(&events), NotificationEvent::Shown));
}

#[test]
fn handler_runs_off_caller_thread_and_may_reenter() {
  let ctx = context(true);
  let (tx, rx) = channel::<Option<String>>();
  let tx = Mutex::new(tx);
  let handle = Notification::new("outer").on_event(move |event| {
    if matches!(event, NotificationEvent::Shown) {
      Notification::new("inner").show();
      let name = std::thread::current().name().map(String::from);
      let _ = tx.lock().unwrap().send(name);
    }
  });
  assert_ne!(handle.id(), 0);
  assert_eq!(ctx.server().notify().summary, "outer");
  let thread = rx.recv_timeout(WAIT).expect("Shown");
  assert_eq!(thread.as_deref(), Some("laufey-notification-events"));
  assert_eq!(ctx.server().notify().summary, "inner");
}

#[test]
fn shown_arrives_once_after_registration_even_before_caller_records_id() {
  let ctx = context(true);
  let slot = Arc::new(OnceLock::<u32>::new());
  let (tx, rx) = channel::<(u32, NotificationEvent, Option<String>)>();
  let tx = Mutex::new(tx);
  let handler_slot = slot.clone();
  let handle = Notification::new("dodo-3").on_event(move |event| {
    let id = *handler_slot.wait();
    let thread = std::thread::current().name().map(String::from);
    let _ = tx.lock().unwrap().send((id, event, thread));
  });
  let call = ctx.server().notify();
  assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
  slot.set(handle.id()).unwrap();

  let (id, event, thread) = rx.recv_timeout(WAIT).expect("Shown");
  assert_eq!(id, handle.id());
  assert!(matches!(event, NotificationEvent::Shown));
  assert_eq!(thread.as_deref(), Some("laufey-notification-events"));

  handle.close();
  assert_eq!(ctx.server().closed_by_app(), call.id);
  let (_, event, _) = rx.recv_timeout(WAIT).expect("Closed");
  assert!(matches!(
    event,
    NotificationEvent::Closed(CloseReason::Closed)
  ));
  if let Ok(extra) = rx.recv_timeout(Duration::from_millis(300)) {
    panic!("unexpected event {:?}", extra.1);
  }
}

#[test]
fn embedder_lock_held_across_close_does_not_deadlock() {
  let ctx = context(true);
  let lock = Arc::new(Mutex::new(()));
  let (tx, events) = channel();
  let tx = Mutex::new(tx);
  let handler_lock = lock.clone();
  let handle = Notification::new("locked").on_event(move |event| {
    let _guard = handler_lock.lock().unwrap();
    let _ = tx.lock().unwrap().send(event);
  });
  let call = ctx.server().notify();
  assert!(matches!(next(&events), NotificationEvent::Shown));

  let (closed_tx, closed) = channel();
  std::thread::spawn(move || {
    let _guard = lock.lock().unwrap();
    handle.close();
    std::thread::sleep(Duration::from_millis(300));
    drop(_guard);
    let _ = closed_tx.send(());
  });
  assert_eq!(ctx.server().closed_by_app(), call.id);
  closed
    .recv_timeout(WAIT)
    .expect("close() deadlocked while the embedder held its lock");
  assert!(matches!(
    next(&events),
    NotificationEvent::Closed(CloseReason::Closed)
  ));
  quiet(&events);
}

#[test]
fn notification_permission_is_granted_without_a_backend() {
  for request in [false, true] {
    let status = Arc::new(Mutex::new(None));
    let slot = status.clone();
    let callback = move |s| *slot.lock().unwrap() = Some(s);
    if request {
      crate::request_permission(crate::PermissionKind::Notifications, callback);
    } else {
      crate::query_permission(crate::PermissionKind::Notifications, callback);
    }
    assert_eq!(
      *status.lock().unwrap(),
      Some(crate::PermissionStatus::Granted)
    );
  }
}
