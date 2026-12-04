# Permissions

laufey lets you query or request the operating system's authorization for a
capability. The only capability today is notifications. The status set mirrors
the Web Permissions API: granted, denied, prompt, and unsupported.

```rust
use laufey::{PermissionKind, PermissionStatus};

laufey::request_permission(PermissionKind::Notifications, |status| {
  if status == PermissionStatus::Granted {
    // The capability is authorized.
  }
});
```

`query_permission` reads the current status without prompting the user.
`request_permission` shows the system prompt only when the status is prompt;
once the user has decided, the operating system returns the cached decision
rather than prompting again. On Linux, macOS and Windows the laufey crate
answers itself, the same way for every backend; permissions are not part of the
C ABI. On other platforms both calls report unsupported.

On macOS laufey asks `UNUserNotificationCenter`, the same notification center it
posts through, and the callback runs on the main thread. A process that is not
bundled — one with no `CFBundleIdentifier`, or a binary that does not live
inside an `.app` — reports unsupported rather than denied, so that an embedder
can distinguish "the user declined" from "this environment cannot be authorized
at all." An application that packages its own `.app` sets its own bundle
identifier and entitlements; laufey hard-codes none of its own. On Windows both
calls report the notification setting of the app's toasts, or granted when
laufey falls back to balloons, on a laufey-owned thread. Linux
(`org.freedesktop.Notifications`) has no permission model, so both calls report
granted immediately, inside the call.
