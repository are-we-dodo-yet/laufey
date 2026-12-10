use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock};

use crate::{Notification, NotificationEvent, NotificationHandle};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
mod linux;
mod logic;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod toast;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub(crate) fn prepare_app_identity() {
  let _ = toast::app_identity();
}

#[cfg(target_os = "android")]
use android as platform;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

pub(crate) type Handler = Arc<dyn Fn(NotificationEvent) + Send + Sync>;
pub(crate) type PermissionCallback =
  Box<dyn FnOnce(crate::PermissionStatus) + Send>;

enum Message {
  Stage(u32),
  Activate(u32),
  Discard(u32),
  Event(u32, NotificationEvent),
  #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
  Call(Box<dyn FnOnce() + Send>),
}

fn messages() -> Option<&'static mpsc::Sender<Message>> {
  static MESSAGES: OnceLock<Option<mpsc::Sender<Message>>> = OnceLock::new();
  MESSAGES
    .get_or_init(|| {
      let (messages, deliveries) = mpsc::channel();
      std::thread::Builder::new()
        .name("laufey-notification-events".into())
        .spawn(move || deliver(deliveries))
        .ok()?;
      Some(messages)
    })
    .as_ref()
}

fn send(message: Message) {
  if let Some(messages) = messages() {
    let _ = messages.send(message);
  }
}

fn handlers() -> MutexGuard<'static, HashMap<u32, Handler>> {
  static HANDLERS: OnceLock<Mutex<HashMap<u32, Handler>>> = OnceLock::new();
  HANDLERS
    .get_or_init(Default::default)
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn stage(handler: Option<Handler>) -> Option<u32> {
  static NEXT_KEY: AtomicU32 = AtomicU32::new(1);
  let messages = messages()?;
  let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
  if let Some(handler) = handler {
    handlers().insert(key, handler);
  }
  let _ = messages.send(Message::Stage(key));
  Some(key)
}

pub(crate) fn show(
  notification: Notification,
  handler: Option<Handler>,
) -> NotificationHandle {
  let Some(key) = stage(handler) else {
    return NotificationHandle { id: 0, key: 0 };
  };
  if !platform::submit(key, notification) {
    discard(key);
    return NotificationHandle { id: 0, key: 0 };
  }
  activate(key);
  NotificationHandle { id: key, key }
}

pub(crate) fn close(key: u32) {
  platform::close(key);
}

pub(crate) fn permission(request: bool, callback: PermissionCallback) {
  platform::permission(request, callback);
}

pub(crate) fn activate(key: u32) {
  send(Message::Activate(key));
}

pub(crate) fn discard(key: u32) {
  send(Message::Discard(key));
}

#[cfg(target_os = "windows")]
pub(crate) fn call(work: impl FnOnce() + Send + 'static) {
  send(Message::Call(Box::new(work)));
}

pub(crate) fn dispatch(key: u32, event: NotificationEvent) {
  send(Message::Event(key, event));
}

fn deliver(deliveries: mpsc::Receiver<Message>) {
  let mut staged: HashMap<u32, Vec<NotificationEvent>> = HashMap::new();
  let mut shown = HashSet::new();
  for message in deliveries {
    match message {
      Message::Stage(key) => {
        staged.insert(key, Vec::new());
      }
      Message::Activate(key) => {
        for event in staged.remove(&key).unwrap_or_default() {
          deliver_one(&mut shown, key, event);
        }
      }
      Message::Discard(key) => {
        staged.remove(&key);
        handlers().remove(&key);
      }
      Message::Call(work) => work(),
      Message::Event(key, event) => match staged.get_mut(&key) {
        Some(pending) => pending.push(event),
        None => deliver_one(&mut shown, key, event),
      },
    }
  }
}

fn deliver_one(shown: &mut HashSet<u32>, key: u32, event: NotificationEvent) {
  let handler = match event {
    NotificationEvent::Closed(_) | NotificationEvent::Error(_) => {
      shown.remove(&key);
      handlers().remove(&key)
    }
    NotificationEvent::Shown => {
      let handler = handlers().get(&key).cloned();
      if handler.is_none() || !shown.insert(key) {
        return;
      }
      handler
    }
    _ => handlers().get(&key).cloned(),
  };
  if let Some(handler) = handler {
    handler(event);
  }
}

#[cfg(test)]
mod tests {
  use std::sync::mpsc::{channel, Receiver};
  use std::sync::{Arc, Mutex};
  use std::time::Duration;

  use super::{activate, discard, dispatch, stage, Handler};
  use crate::{CloseReason, NotificationEvent};

  const WAIT: Duration = Duration::from_secs(5);

  fn staged() -> (u32, Receiver<(NotificationEvent, Option<String>)>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let handler: Handler = Arc::new(move |event| {
      let thread = std::thread::current().name().map(String::from);
      let _ = tx.lock().unwrap().send((event, thread));
    });
    (stage(Some(handler)).expect("dispatch thread"), rx)
  }

  fn quiet(events: &Receiver<(NotificationEvent, Option<String>)>) {
    if let Ok((event, _)) = events.recv_timeout(Duration::from_millis(300)) {
      panic!("unexpected event {event:?}");
    }
  }

  #[test]
  fn events_before_activation_wait_and_keep_order() {
    let (key, events) = staged();
    dispatch(key, NotificationEvent::Shown);
    dispatch(key, NotificationEvent::Clicked);
    quiet(&events);
    activate(key);
    let (event, thread) = events.recv_timeout(WAIT).expect("Shown");
    assert!(matches!(event, NotificationEvent::Shown));
    assert_eq!(thread.as_deref(), Some("laufey-notification-events"));
    assert!(matches!(
      events.recv_timeout(WAIT).expect("Clicked").0,
      NotificationEvent::Clicked
    ));
  }

  #[test]
  fn shown_is_delivered_once() {
    let (key, events) = staged();
    activate(key);
    dispatch(key, NotificationEvent::Shown);
    dispatch(key, NotificationEvent::Shown);
    assert!(matches!(
      events.recv_timeout(WAIT).expect("Shown").0,
      NotificationEvent::Shown
    ));
    quiet(&events);
  }

  #[test]
  fn nothing_is_delivered_after_closed_or_error() {
    let (key, events) = staged();
    activate(key);
    dispatch(key, NotificationEvent::Closed(CloseReason::Closed));
    dispatch(key, NotificationEvent::Shown);
    dispatch(key, NotificationEvent::Closed(CloseReason::Expired));
    assert!(matches!(
      events.recv_timeout(WAIT).expect("Closed").0,
      NotificationEvent::Closed(CloseReason::Closed)
    ));
    quiet(&events);

    let (key, events) = staged();
    activate(key);
    dispatch(key, NotificationEvent::Error("failed".into()));
    dispatch(key, NotificationEvent::Closed(CloseReason::Closed));
    assert!(matches!(
      events.recv_timeout(WAIT).expect("Error").0,
      NotificationEvent::Error(_)
    ));
    quiet(&events);
  }

  #[test]
  fn discarded_notification_delivers_nothing() {
    let (key, events) = staged();
    dispatch(key, NotificationEvent::Shown);
    dispatch(key, NotificationEvent::Closed(CloseReason::Unknown));
    discard(key);
    dispatch(key, NotificationEvent::Shown);
    quiet(&events);
  }
}
