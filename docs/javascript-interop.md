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

## Trusted origins

A binding runs with your process's permissions, and the window can navigate away
from your app. So a window only gives the namespace object to documents from the
origins it trusts, and rejects calls from any other document before they reach a
binding.

By default a window trusts the origin of the URL passed to `Window::load`, so
pages it navigates to elsewhere cannot call bindings. A `data:` URL, or HTML
loaded without a base URL, has an opaque origin and is never trusted: serve the
page from a URL instead, for example through a
[custom scheme handler](c-abi.md#custom-url-scheme-handler-api--26) or a
loopback HTTP server.

To trust other origins, replacing the default, call `set_trusted_origins`. Each
entry is reduced to its origin, and an entry without one is an error:

```rust
win.set_trusted_origins(&["app://localhost", "https://accounts.example.com"])?;
```

`trust_any_origin` trusts every document whose origin is not opaque, including
any website the window reaches. Prefer listing origins.

`JsCall::sender_url` carries the URL of the document that made the call, for
bindings that need a finer decision, such as one that only one of several
trusted origins may call. The backend takes it from the engine's own record of
the sending frame, so the page cannot forge it. Only its origin is reliable:
some backends do not follow `history.pushState` or fragment changes. See the
[C ABI](c-abi.md#javascript-call-flow) for how each backend determines it.

Since API 36, pages with an opaque origin and pages on origins the window does
not trust can no longer call bindings. To migrate, serve `data:` pages from a
URL, and call `set_trusted_origins` for any other origin whose pages must call
bindings.
