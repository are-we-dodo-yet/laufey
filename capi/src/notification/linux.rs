use std::collections::HashMap;
use std::future::{poll_fn, Future};
use std::num::NonZeroUsize;
use std::pin::{pin, Pin};
use std::sync::OnceLock;
use std::task::Poll;
use std::time::Duration;

use futures_core::Stream;
use tokio::sync::{mpsc, oneshot};
use zbus::message::{Sequence, Type};
use zbus::Variant;
use zbus::{Connection, Message, MessageStream};

use super::dispatch;
use super::logic::decode_png;
use crate::{CloseReason, Notification, NotificationEvent};

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;

const SERVER: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const INTERFACE: &str = "org.freedesktop.Notifications";
const BUS: &str = "org.freedesktop.DBus";
const SIGNALS: &str = "type='signal',interface='org.freedesktop.Notifications',path='/org/freedesktop/Notifications'";
const OWNER_CHANGES: &str = "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.Notifications'";
const CALL_TIMEOUT: Duration =
  Duration::from_secs(if cfg!(test) { 2 } else { 10 });
const MAX_QUEUED: NonZeroUsize = match NonZeroUsize::new(1024) {
  Some(max) => max,
  None => NonZeroUsize::MIN,
};

enum Command {
  Show(u32, Box<Notification>),
  Close(u32),
}

fn commands() -> Option<&'static mpsc::UnboundedSender<Command>> {
  static COMMANDS: OnceLock<Option<mpsc::UnboundedSender<Command>>> =
    OnceLock::new();
  COMMANDS
    .get_or_init(|| {
      let (commands, queue) = mpsc::unbounded_channel();
      std::thread::Builder::new()
        .name("laufey-notifications".into())
        .spawn(move || zbus::block_on(run(queue)))
        .ok()?;
      Some(commands)
    })
    .as_ref()
}

pub(super) fn submit(key: u32, notification: Notification) -> bool {
  commands().is_some_and(|commands| {
    commands
      .send(Command::Show(key, Box::new(notification)))
      .is_ok()
  })
}

pub(super) fn permission(_request: bool, callback: super::PermissionCallback) {
  callback(crate::PermissionStatus::Granted);
}

pub(super) fn close(key: u32) {
  if let Some(commands) = commands() {
    let _ = commands.send(Command::Close(key));
  }
}

enum Wake {
  Message(Option<zbus::Result<Message>>),
  Command(Option<Command>),
}

async fn run(mut commands: mpsc::UnboundedReceiver<Command>) {
  let mut client = Client::default();
  loop {
    let wake = poll_fn(|cx| {
      if let Some(bus) = client.bus.as_mut() {
        if let Poll::Ready(message) = Pin::new(&mut bus.messages).poll_next(cx)
        {
          return Poll::Ready(Wake::Message(message));
        }
      }
      commands.poll_recv(cx).map(Wake::Command)
    })
    .await;
    match wake {
      Wake::Message(Some(Ok(message))) => client.message(&message).await,
      Wake::Message(_) => client.disconnected(),
      Wake::Command(Some(Command::Show(id, notification))) => {
        client.show(id, &notification).await
      }
      Wake::Command(Some(Command::Close(id))) => client.close(id).await,
      Wake::Command(None) => return,
    }
  }
}

struct Bus {
  connection: Connection,
  messages: MessageStream,
}

struct Live {
  server: String,
  server_id: u32,
  shown_at: Sequence,
  tag: Option<String>,
}

#[derive(Default)]
struct Client {
  bus: Option<Bus>,
  body_markup: Option<bool>,
  live: HashMap<u32, Live>,
  by_server_id: HashMap<u32, u32>,
  tags: HashMap<String, u32>,
}

impl Client {
  async fn connect(&mut self) -> Result<Connection, String> {
    if let Some(bus) = &self.bus {
      if !bus.connection.is_closed() {
        return Ok(bus.connection.clone());
      }
      self.disconnected();
    }
    let connecting = async {
      let connection = zbus::connection::Builder::session()
        .method_timeout(CALL_TIMEOUT)
        .max_queued(MAX_QUEUED)
        .build()
        .await?;
      let messages = MessageStream::from(&connection);
      for rule in [SIGNALS, OWNER_CHANGES] {
        connection
          .call_method(
            Some(BUS),
            "/org/freedesktop/DBus",
            Some(BUS),
            "AddMatch",
            &rule,
          )
          .await?;
      }
      Ok::<_, zbus::Error>(Bus {
        connection,
        messages,
      })
    };
    match timeout(CALL_TIMEOUT, connecting).await {
      Some(Ok(bus)) => {
        let connection = bus.connection.clone();
        self.bus = Some(bus);
        Ok(connection)
      }
      Some(Err(error)) => Err(format!("session bus: {error}")),
      None => Err(format!("session bus: no answer within {CALL_TIMEOUT:?}")),
    }
  }

  fn disconnected(&mut self) {
    self.bus = None;
    self.body_markup = None;
    self.tags.clear();
    self.by_server_id.clear();
    for (id, _) in self.live.drain() {
      dispatch(id, NotificationEvent::Closed(CloseReason::Unknown));
    }
  }

  fn remember(&mut self, id: u32, live: Live) {
    self.by_server_id.insert(live.server_id, id);
    if let Some(tag) = &live.tag {
      self.tags.insert(tag.clone(), id);
    }
    self.live.insert(id, live);
  }

  fn forget(&mut self, id: u32) -> Option<Live> {
    let live = self.live.remove(&id)?;
    if self.by_server_id.get(&live.server_id) == Some(&id) {
      self.by_server_id.remove(&live.server_id);
    }
    if let Some(tag) = &live.tag {
      if self.tags.get(tag) == Some(&id) {
        self.tags.remove(tag);
      }
    }
    Some(live)
  }

  fn lookup(
    &self,
    signal: &Message,
    server: &str,
    server_id: u32,
  ) -> Option<u32> {
    let id = *self.by_server_id.get(&server_id)?;
    let live = self.live.get(&id)?;
    (live.server == server && signal.recv_position() > live.shown_at)
      .then_some(id)
  }

  async fn show(&mut self, id: u32, notification: &Notification) {
    let tag = notification.tag.clone().filter(|tag| !tag.is_empty());
    let replaced = tag
      .as_ref()
      .and_then(|tag| self.tags.get(tag).copied())
      .and_then(|old| {
        let live = self.live.get(&old)?;
        Some((old, live.server.clone(), live.server_id))
      });
    let replaces_id = replaced.as_ref().map_or(0, |(_, _, id)| *id);

    let mut shown = self.notify(notification, replaces_id).await;
    let stale = self.bus.as_ref().is_some_and(|b| b.connection.is_closed());
    if shown.is_err() && stale {
      shown = self.notify(notification, replaces_id).await;
    }
    let (server, server_id, shown_at) = match shown {
      Ok(shown) => shown,
      Err(error) => return dispatch(id, NotificationEvent::Error(error)),
    };
    if let Some((old, old_server, old_server_id)) = replaced {
      self.forget(old);
      if (old_server.as_str(), old_server_id) != (server.as_str(), server_id) {
        self.close_on_server(&old_server, old_server_id).await;
      }
      dispatch(old, NotificationEvent::Closed(CloseReason::Closed));
    }
    self.remember(
      id,
      Live {
        server,
        server_id,
        shown_at,
        tag,
      },
    );
    dispatch(id, NotificationEvent::Shown);
  }

  async fn notify(
    &mut self,
    notification: &Notification,
    replaces_id: u32,
  ) -> Result<(String, u32, Sequence), String> {
    let connection = self.connect().await?;
    let markup = match self.body_markup {
      Some(markup) => markup,
      None => {
        let capabilities: Vec<String> = connection
          .call_method(
            Some(SERVER),
            PATH,
            Some(INTERFACE),
            "GetCapabilities",
            &(),
          )
          .await
          .and_then(|reply| reply.body().deserialize())
          .map_err(|error| format!("GetCapabilities: {error}"))?;
        let markup = capabilities.iter().any(|c| c == "body-markup");
        self.body_markup = Some(markup);
        markup
      }
    };

    let app_name = env("LAUFEY_APP_NAME")
      .or_else(|| env("LAUFEY_APP_ID"))
      .or_else(executable_name)
      .unwrap_or_default();
    let app_icon = env("LAUFEY_APP_ICON").unwrap_or_default();
    let body = match &notification.body {
      Some(body) if markup => escape_markup(body),
      Some(body) => body.clone(),
      None => String::new(),
    };
    let mut actions = vec!["default", ""];
    for action in &notification.actions {
      actions.extend([action.id.as_str(), action.title.as_str()]);
    }
    let mut hints: HashMap<&str, Variant> = HashMap::new();
    if let Some(app_id) = env("LAUFEY_APP_ID") {
      hints.insert("desktop-entry", Variant::from(app_id));
    }
    if notification.silent == Some(true) {
      hints.insert("suppress-sound", Variant::from(true));
    }
    if let Some(image) = notification.icon.as_deref().and_then(image_data) {
      hints.insert("image-data", image);
    }
    let expire_timeout: i32 = match notification.require_interaction {
      Some(true) => 0,
      _ => -1,
    };

    let reply = connection
      .call_method(
        Some(SERVER),
        PATH,
        Some(INTERFACE),
        "Notify",
        &(
          app_name,
          replaces_id,
          app_icon,
          &notification.title,
          body,
          actions,
          hints,
          expire_timeout,
        ),
      )
      .await
      .map_err(|error| format!("Notify: {error}"))?;
    let server = reply
      .header()
      .sender()
      .map(|sender| sender.to_string())
      .unwrap_or_default();
    let server_id = reply
      .body()
      .deserialize::<u32>()
      .map_err(|error| format!("Notify: {error}"))?;
    Ok((server, server_id, reply.recv_position()))
  }

  async fn close(&mut self, id: u32) {
    let Some(live) = self.forget(id) else {
      return;
    };
    self.close_on_server(&live.server, live.server_id).await;
    dispatch(id, NotificationEvent::Closed(CloseReason::Closed));
  }

  async fn close_on_server(&self, server: &str, server_id: u32) {
    let Some(bus) = &self.bus else {
      return;
    };
    let _ = bus
      .connection
      .call_method(
        Some(server),
        PATH,
        Some(INTERFACE),
        "CloseNotification",
        &server_id,
      )
      .await;
  }

  async fn message(&mut self, message: &Message) {
    let header = message.header();
    if header.message_type() != Type::Signal {
      return;
    }
    let Some(sender) = header.sender().map(|sender| sender.to_string()) else {
      return;
    };
    let interface = header.interface().map(|i| i.as_str());
    let member = header.member().map(|m| m.as_str());
    match (interface, member) {
      (Some(INTERFACE), Some("ActionInvoked")) => {
        if let Ok((server_id, action)) =
          message.body().deserialize::<(u32, String)>()
        {
          self
            .action_invoked(message, &sender, server_id, action)
            .await;
        }
      }
      (Some(INTERFACE), Some("NotificationClosed")) => {
        if let Ok((server_id, reason)) =
          message.body().deserialize::<(u32, u32)>()
        {
          if let Some(id) = self.lookup(message, &sender, server_id) {
            self.forget(id);
            dispatch(id, NotificationEvent::Closed(close_reason(reason)));
          }
        }
      }
      (Some(BUS), Some("NameOwnerChanged")) if sender == BUS => {
        if let Ok((name, _, owner)) =
          message.body().deserialize::<(String, String, String)>()
        {
          if name == SERVER {
            self.server_changed(&owner);
          }
        }
      }
      _ => {}
    }
  }

  async fn action_invoked(
    &mut self,
    signal: &Message,
    server: &str,
    server_id: u32,
    action: String,
  ) {
    let Some(id) = self.lookup(signal, server, server_id) else {
      return;
    };
    dispatch(
      id,
      match action.as_str() {
        "default" => NotificationEvent::Clicked,
        _ => NotificationEvent::Action(action),
      },
    );
    if let Some(live) = self.forget(id) {
      self.close_on_server(&live.server, live.server_id).await;
    }
    dispatch(id, NotificationEvent::Closed(CloseReason::Dismissed));
  }

  fn server_changed(&mut self, owner: &str) {
    self.body_markup = None;
    let gone: Vec<u32> = self
      .live
      .iter()
      .filter(|(_, live)| live.server != owner)
      .map(|(id, _)| *id)
      .collect();
    for id in gone {
      self.forget(id);
      dispatch(id, NotificationEvent::Closed(CloseReason::Unknown));
    }
  }
}

fn close_reason(reason: u32) -> CloseReason {
  match reason {
    1 => CloseReason::Expired,
    2 => CloseReason::Dismissed,
    3 => CloseReason::Closed,
    _ => CloseReason::Unknown,
  }
}

async fn timeout<T>(
  limit: Duration,
  work: impl Future<Output = T>,
) -> Option<T> {
  let (expire, mut expired) = oneshot::channel::<()>();
  let timer = std::thread::Builder::new()
    .name("laufey-notification-timer".into())
    .spawn(move || {
      std::thread::sleep(limit);
      let _ = expire.send(());
    });
  if timer.is_err() {
    return Some(work.await);
  }
  let mut work = pin!(work);
  poll_fn(|cx| {
    if let Poll::Ready(value) = work.as_mut().poll(cx) {
      return Poll::Ready(Some(value));
    }
    Pin::new(&mut expired).poll(cx).map(|_| None)
  })
  .await
}

fn env(key: &str) -> Option<String> {
  std::env::var(key).ok().filter(|value| !value.is_empty())
}

fn executable_name() -> Option<String> {
  let path = std::env::current_exe().ok()?;
  Some(path.file_name()?.to_string_lossy().into_owned())
}

fn image_data(png: &[u8]) -> Option<Variant<'static>> {
  let image = decode_png(png)?;
  let width = i32::try_from(image.width).ok()?;
  let height = i32::try_from(image.height).ok()?;
  let rowstride = width.checked_mul(4)?;
  Some(Variant::from((
    width,
    height,
    rowstride,
    true,
    8i32,
    4i32,
    image.pixels,
  )))
}

pub(crate) fn escape_markup(text: &str) -> String {
  let mut escaped = String::with_capacity(text.len());
  for c in text.chars() {
    match c {
      '&' => escaped.push_str("&amp;"),
      '<' => escaped.push_str("&lt;"),
      '>' => escaped.push_str("&gt;"),
      '"' => escaped.push_str("&quot;"),
      '\'' => escaped.push_str("&apos;"),
      c => escaped.push(c),
    }
  }
  escaped
}
