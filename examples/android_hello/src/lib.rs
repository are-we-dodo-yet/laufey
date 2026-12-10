use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use laufey::{
  Notification, NotificationEvent, NotificationHandle, PermissionKind,
  PermissionStatus, Value, Window,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

const PAGE: &str = include_str!("index.html");

enum Event {
  Bridge(bool, String),
  Script(Result<Value, Value>),
  Notify,
  Permission(PermissionStatus),
  Notification(NotificationEvent),
  CloseRequested(u32),
}

laufey::main!(hello_main);

fn hello_main() {
  let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
  runtime.block_on(run());
}

async fn run() {
  tokio::spawn(laufey::run());

  let listener = TcpListener::bind("127.0.0.1:0")
    .await
    .expect("bind loopback");
  let port = listener.local_addr().expect("local address").port();
  let token = Arc::new(random_token());
  tokio::spawn(serve(listener, token.clone()));

  let (tx, mut rx) = mpsc::unbounded_channel::<Event>();
  let report_tx = tx.clone();
  let notify_tx = tx.clone();
  let close_tx = tx.clone();
  let window = Window::new(800, 600)
    .title("laufey hello")
    .bind("echo", |call| {
      let value = call.args.first().cloned().unwrap_or(Value::Null);
      call.resolve(value);
    })
    .bind("report", move |call| {
      let ok = call.args.first().and_then(Value::as_bool).unwrap_or(false);
      let detail = call
        .args
        .get(1)
        .and_then(Value::as_string)
        .unwrap_or_default()
        .to_string();
      let _ = report_tx.send(Event::Bridge(ok, detail));
      call.resolve(Value::Null);
    })
    .bind("notify", move |call| {
      let _ = notify_tx.send(Event::Notify);
      call.resolve(Value::Null);
    })
    .bind("quit", |call| {
      call.resolve(Value::Null);
      laufey::quit();
    })
    .on_close_requested(move |event| {
      let _ = close_tx.send(Event::CloseRequested(event.window_id));
    })
    .load(&format!("http://127.0.0.1:{port}/__laufey_auth?t={token}"));
  eprintln!("[hello] window {} serving 127.0.0.1:{port}", window.id());
  laufey::query_permission(PermissionKind::Notifications, |status| {
    eprintln!("[hello] initial notification permission {status:?}");
  });

  let mut self_test = true;
  let mut passed = true;
  let mut notification: Option<NotificationHandle> = None;
  while let Some(event) = rx.recv().await {
    match event {
      Event::Bridge(ok, detail) => {
        eprintln!("[hello] bridge {} {detail}", verdict(ok));
        passed &= ok;
        let script_tx = tx.clone();
        window.execute_js(
          "1 + 1",
          Some(move |result| {
            let _ = script_tx.send(Event::Script(result));
          }),
        );
      }
      Event::Script(result) => {
        let ok = matches!(result, Ok(Value::Int(2)))
          || matches!(result, Ok(Value::Double(v)) if v == 2.0);
        eprintln!("[hello] execute_js {}", verdict(ok));
        passed &= ok;
        let permission_tx = tx.clone();
        laufey::request_permission(
          PermissionKind::Notifications,
          move |status| {
            let _ = permission_tx.send(Event::Permission(status));
          },
        );
      }
      Event::Notify => {
        self_test = false;
        let permission_tx = tx.clone();
        laufey::request_permission(
          PermissionKind::Notifications,
          move |status| {
            let _ = permission_tx.send(Event::Permission(status));
          },
        );
      }
      Event::Permission(status) => {
        eprintln!("[hello] notification permission {status:?}");
        if status != PermissionStatus::Granted {
          if self_test {
            eprintln!("[hello] notification N/A");
            finish(passed);
            self_test = false;
          }
          continue;
        }
        let event_tx = tx.clone();
        let handle = Notification::new("laufey hello")
          .body("Notification from the Rust runtime")
          .tag("hello")
          .on_event(move |event| {
            let _ = event_tx.send(Event::Notification(event));
          });
        eprintln!("[hello] notification id {}", handle.id());
        notification = Some(handle);
      }
      Event::Notification(event) => {
        eprintln!("[hello] notification {event:?}");
        if self_test && matches!(event, NotificationEvent::Shown) {
          tokio::time::sleep(Duration::from_secs(3)).await;
          if let Some(handle) = notification.take() {
            handle.close();
          }
          eprintln!("[hello] notification closed");
          finish(passed);
          self_test = false;
        }
      }
      Event::CloseRequested(id) => {
        eprintln!("[hello] close requested {id}");
        Window::from_id(id).close();
      }
    }
  }
}

fn verdict(ok: bool) -> &'static str {
  if ok {
    "PASS"
  } else {
    "FAIL"
  }
}

fn finish(passed: bool) {
  eprintln!("[hello] OVERALL {}", verdict(passed));
}

fn random_token() -> String {
  let mut bytes = [0u8; 16];
  std::fs::File::open("/dev/urandom")
    .and_then(|mut file| file.read_exact(&mut bytes))
    .expect("random token");
  bytes.iter().map(|b| format!("{b:02x}")).collect()
}

async fn serve(listener: TcpListener, token: Arc<String>) {
  loop {
    let Ok((stream, _)) = listener.accept().await else {
      continue;
    };
    let token = token.clone();
    tokio::spawn(async move {
      let _ = respond(stream, &token).await;
    });
  }
}

async fn respond(mut stream: TcpStream, token: &str) -> std::io::Result<()> {
  let mut request = Vec::new();
  let mut chunk = [0u8; 4096];
  while !request.windows(4).any(|w| w == b"\r\n\r\n") {
    let read = stream.read(&mut chunk).await?;
    if read == 0 || request.len() > 64 * 1024 {
      return Ok(());
    }
    request.extend_from_slice(&chunk[..read]);
  }
  let head = String::from_utf8_lossy(&request);
  let mut lines = head.split("\r\n");
  let path = lines
    .next()
    .and_then(|line| line.split(' ').nth(1))
    .unwrap_or("/")
    .to_string();
  let cookie = format!("laufey={token}");
  let authorized = lines
    .take_while(|line| !line.is_empty())
    .filter_map(|line| line.split_once(':'))
    .filter(|(name, _)| name.trim().eq_ignore_ascii_case("cookie"))
    .flat_map(|(_, value)| value.split(';'))
    .any(|pair| pair.trim() == cookie);
  let response = if let Some(candidate) = path.strip_prefix("/__laufey_auth?t=")
  {
    if candidate == token {
      format!(
        "HTTP/1.1 302 Found\r\nLocation: /\r\nSet-Cookie: {cookie}; HttpOnly; SameSite=Strict; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
      )
    } else {
      plain(403, "Forbidden")
    }
  } else if !authorized {
    plain(403, "Forbidden")
  } else if path == "/" {
    format!(
      "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
      PAGE.len()
    )
  } else {
    plain(404, "Not Found")
  };
  stream.write_all(response.as_bytes()).await?;
  stream.shutdown().await
}

fn plain(status: u16, reason: &str) -> String {
  format!(
    "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reason}",
    reason.len()
  )
}
