# JavaScript interop

JavaScript interop lets the page and your Rust code call each other. You expose
native functions under a namespace object in the page; when the page calls one,
it receives a promise, and your Rust handler resolves or rejects it. Your code
can also evaluate a script in a window and read back its result.

```rust
use laufey::{Value, Window};

let win = Window::new(800, 600)
  .bind("greet", |call| {
    let name = call.args.first().and_then(|v| v.as_string()).unwrap_or("World");
    call.resolve(Value::String(format!("Hello, {name}!")));
  })
  .bind_async("fetchUser", |call| async move {
    let user = load_user().await;
    call.resolve(user);
  })
  .load("index.html");

// Evaluate a script in the page and read the result.
win.execute_js("document.title", Some(|result, _error| println!("{result:?}")));
```

```js
// In the page:
const message = await Laufey.greet("Ada"); // "Hello, Ada!"
```

Arguments and results cross the boundary as a `Value`, which models the JSON
types — null, boolean, integer, double, string, list, and dictionary — along
with binary blobs. When the page passes a JavaScript function as an argument, it
arrives as a callback value that you can invoke later and must release when you
are finished with it. The namespace object is named `Laufey` by default; call
`laufey::set_js_namespace` before creating any windows to change it. All
handlers run on the user-interface thread. None of this is available on the
Winit backend, which has no JavaScript engine.

## Checking the sender

A binding runs with your process's permissions, but the namespace object is
injected into whatever page the window shows, including one it navigated to
after leaving your app. `JsCall::sender_url` carries the URL of the document
that made the call, so a handler can refuse calls from pages that are not yours:

```rust
const APP_ORIGIN: &str = "app://localhost";

win.add_binding("readSettings", |call| {
  // Compare origins: some backends report the URL the document was loaded
  // from, not where pushState or a fragment change moved it since.
  let from_app = call.sender_url.as_deref().is_some_and(|url| {
    url
      .strip_prefix(APP_ORIGIN)
      .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
  });
  if !from_app {
    call.reject(Value::String("untrusted sender".into()));
    return;
  }
  call.resolve(load_settings());
});
```

The backend takes the URL from the engine's own record of the frame that sent
the message, so the page cannot forge it. `sender_url` is `None` whenever the
backend cannot vouch for the sender, for example a call racing a navigation;
treat that as untrusted too. See the [C ABI](c-abi.md#javascript-call-flow) for
how each backend determines it.
