//! Serves an example's page over loopback HTTP.
//!
//! A window only gives the JS bridge to documents from the origin it loads
//! (see `Window::load`), and a `data:` URL has no origin. Serving the page
//! from `http://127.0.0.1:<port>` gives it one on every backend.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

/// Answers every request on a free loopback port with `html` and returns the
/// page's URL, to pass to `Window::load`. Serves until the process exits.
pub fn serve(html: &'static str) -> String {
  let listener =
    TcpListener::bind(("127.0.0.1", 0)).expect("bind a loopback port");
  let url = format!("http://{}/", listener.local_addr().unwrap());
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      respond(stream, html);
    }
  });
  url
}

fn respond(mut stream: TcpStream, html: &str) {
  // Drain the request head; its content does not matter.
  let mut head = Vec::new();
  let mut buf = [0; 1024];
  while !head.windows(4).any(|w| w == b"\r\n\r\n") {
    match stream.read(&mut buf) {
      Ok(0) | Err(_) => return,
      Ok(n) => head.extend_from_slice(&buf[..n]),
    }
  }
  let _ = write!(
    stream,
    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
     Content-Length: {}\r\nConnection: close\r\n\r\n{html}",
    html.len()
  );
}
