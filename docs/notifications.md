# Notifications

laufey can post system notifications. The options mirror a subset of the Web
Notifications API: a title and body, an icon, a tag that replaces an earlier
notification carrying the same tag, a silent flag, a require-interaction flag,
and action buttons. Notifications are application-scoped.

```rust
use laufey::Notification;

let handle = Notification::new("Build finished")
  .body("3 warnings")
  .icon(include_bytes!("icon.png").to_vec())
  .tag("build")
  .action("rebuild", "Rebuild")
  .on_event(|event| println!("{event:?}")) // shown, clicked, closed, or action
  .show();

handle.close();
```

Events are delivered asynchronously on a laufey-owned dispatch thread, on every
platform and backend. The handler is registered before the notification is
handed to the system, and it never runs inside `on_event` or `close`, and never
while laufey holds a lock, so an application may hold its own lock across
`close` or call back into laufey from the handler. Each notification reports
`Shown` exactly once, when the system accepted it, or `Error` when it could not
be shown. Events of one notification arrive in order and end with exactly one
`Closed` or `Error`, after which nothing more is delivered: a click or an action
button is followed by `Closed`, a notification replaced through its tag reports
`Closed`, and `close` on a live notification produces `Closed`. The handler can
run before `on_event` has returned the handle, so a handler that needs the
notification id has to wait for the caller to record it.
