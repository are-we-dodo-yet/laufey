use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{fence, AtomicUsize, Ordering};
use std::sync::{mpsc, OnceLock};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
  CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO,
  BITMAPV5HEADER, BI_BITFIELDS, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
  Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIIF_LARGE_ICON,
  NIIF_NOSOUND, NIIF_USER, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  CreateIconIndirect, CreateWindowExW, DefWindowProcW, DestroyIcon,
  DispatchMessageW, GetMessageW, LoadIconW, LoadImageW, PostMessageW,
  RegisterClassExW, TranslateMessage, HICON, HWND_MESSAGE, ICONINFO,
  IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, MSG, WM_APP,
  WNDCLASSEXW,
};

use super::dispatch;
use super::logic::{
  balloon_outcome, decode_png, is_terminal, outcome_events, rgba_to_bgra,
  utf16_field, Registry,
};
use super::toast::{self, Backend};
use crate::{CloseReason, Notification, NotificationEvent};

const WM_WAKE: u32 = WM_APP + 63;
const WM_BALLOON: u32 = WM_APP + 64;
const FIRST_UID: u32 = 0x4000;
const DEFAULT_ICON_RESOURCE: usize = 32512;

enum Command {
  Show(u32, Box<Notification>),
  Close(u32),
  Forget(u32),
  Permission(super::PermissionCallback),
}

struct Icon {
  handle: HICON,
  owned: bool,
}

static WINDOW: AtomicUsize = AtomicUsize::new(0);

thread_local! {
  static QUEUE: RefCell<Option<mpsc::Receiver<Command>>> =
    const { RefCell::new(None) };
  static LIVE: RefCell<Registry<u32, Icon>> = RefCell::new(Registry::default());
  static NEXT_UID: Cell<u32> = const { Cell::new(FIRST_UID) };
  static BACKEND: RefCell<Option<Rc<Backend>>> = const { RefCell::new(None) };
}

fn commands() -> Option<&'static mpsc::Sender<Command>> {
  static COMMANDS: OnceLock<Option<mpsc::Sender<Command>>> = OnceLock::new();
  COMMANDS
    .get_or_init(|| {
      let (commands, queue) = mpsc::channel();
      std::thread::Builder::new()
        .name("laufey-notifications".into())
        .spawn(move || run(queue))
        .ok()?;
      Some(commands)
    })
    .as_ref()
}

pub(super) fn submit(key: u32, notification: Notification) -> bool {
  send(Command::Show(key, Box::new(notification))).is_ok()
}

pub(super) fn permission(_request: bool, callback: super::PermissionCallback) {
  if let Err(Command::Permission(callback)) =
    send(Command::Permission(callback))
  {
    callback(crate::PermissionStatus::Unsupported);
  }
}

pub(super) fn close(key: u32) {
  let _ = send(Command::Close(key));
}

pub(super) fn forget_toast(key: u32) {
  let _ = send(Command::Forget(key));
}

fn send(command: Command) -> Result<(), Command> {
  let Some(commands) = commands() else {
    return Err(command);
  };
  commands.send(command).map_err(|error| error.0)?;
  fence(Ordering::SeqCst);
  let window = WINDOW.load(Ordering::SeqCst);
  if window != 0 {
    unsafe { PostMessageW(window as HWND, WM_WAKE, 0, 0) };
  }
  Ok(())
}

fn backend() -> Rc<Backend> {
  if let Some(backend) = BACKEND.with(|slot| slot.borrow().clone()) {
    return backend;
  }
  let backend = Rc::new(Backend::open());
  BACKEND.with(|slot| *slot.borrow_mut() = Some(backend.clone()));
  backend
}

fn run(queue: mpsc::Receiver<Command>) {
  toast::init_thread();
  let window = unsafe { create_window() };
  if window.is_null() {
    for command in queue {
      match command {
        Command::Show(key, _) => dispatch(
          key,
          NotificationEvent::Error(
            "could not create the notification window".into(),
          ),
        ),
        Command::Permission(callback) => {
          callback(crate::PermissionStatus::Unsupported)
        }
        Command::Close(_) | Command::Forget(_) => {}
      }
    }
    return;
  }
  QUEUE.with(|slot| *slot.borrow_mut() = Some(queue));
  WINDOW.store(window as usize, Ordering::SeqCst);
  fence(Ordering::SeqCst);
  drain(window);
  unsafe {
    let mut message: MSG = std::mem::zeroed();
    while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
      TranslateMessage(&message);
      DispatchMessageW(&message);
    }
  }
}

unsafe fn create_window() -> HWND {
  let instance = GetModuleHandleW(std::ptr::null());
  let class_name: Vec<u16> =
    "LaufeyNotificationWindow\0".encode_utf16().collect();
  let mut class: WNDCLASSEXW = std::mem::zeroed();
  class.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
  class.lpfnWndProc = Some(window_proc);
  class.hInstance = instance;
  class.lpszClassName = class_name.as_ptr();
  RegisterClassExW(&class);
  CreateWindowExW(
    0,
    class_name.as_ptr(),
    [0u16].as_ptr(),
    0,
    0,
    0,
    0,
    0,
    HWND_MESSAGE,
    std::ptr::null_mut(),
    instance,
    std::ptr::null(),
  )
}

unsafe extern "system" fn window_proc(
  window: HWND,
  message: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  match message {
    WM_WAKE => {
      drain(window);
      0
    }
    WM_BALLOON => {
      balloon_event(window, wparam as u32, (lparam as u32) & 0xFFFF);
      0
    }
    _ => DefWindowProcW(window, message, wparam, lparam),
  }
}

fn drain(window: HWND) {
  loop {
    let command =
      QUEUE.with(|slot| slot.try_borrow().ok()?.as_ref()?.try_recv().ok());
    match command {
      Some(Command::Show(key, notification)) => match &*backend() {
        Backend::Toast(toasts) => toasts.show(key, &notification),
        Backend::Disabled(reason) => dispatch(
          key,
          NotificationEvent::Error(format!("notifications are {reason}")),
        ),
        Backend::Balloon => show(window, key, &notification),
      },
      Some(Command::Close(key)) => {
        let closed = match &*backend() {
          Backend::Toast(toasts) => toasts.close(key),
          _ => false,
        };
        if !closed {
          remove(window, key, CloseReason::Closed);
        }
      }
      Some(Command::Forget(key)) => toast::forget(key),
      Some(Command::Permission(callback)) => {
        let status = backend().permission();
        super::call(move || callback(status));
      }
      None => return,
    }
  }
}

fn show(window: HWND, key: u32, notification: &Notification) {
  let tag = notification.tag.as_deref();
  let replaced = LIVE.with(|live| live.borrow().tagged(tag));
  if let Some(old) = replaced {
    remove(window, old, CloseReason::Closed);
  }

  let uid = NEXT_UID.with(|next| {
    let uid = next.get();
    next.set(uid.wrapping_add(1).max(FIRST_UID));
    uid
  });
  let icon = match notification.icon.as_deref().and_then(icon_from_png) {
    Some(handle) => Icon {
      handle,
      owned: true,
    },
    None => Icon {
      handle: default_icon(),
      owned: false,
    },
  };

  let body = match notification.body.as_deref() {
    Some(body) if !body.is_empty() => body,
    _ => " ",
  };
  let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
  data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
  data.hWnd = window;
  data.uID = uid;
  data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_INFO;
  data.uCallbackMessage = WM_BALLOON;
  data.hIcon = icon.handle;
  data.szInfoTitle = utf16_field(&notification.title);
  data.szInfo = utf16_field(body);
  data.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
  if notification.silent == Some(true) {
    data.dwInfoFlags |= NIIF_NOSOUND;
  }

  if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
    destroy(icon);
    dispatch(
      key,
      NotificationEvent::Error(
        "Shell_NotifyIcon could not add the balloon".into(),
      ),
    );
    return;
  }
  LIVE.with(|live| live.borrow_mut().insert(key, uid, tag, icon));
  #[cfg(test)]
  tests::record(key, uid);
  dispatch(key, NotificationEvent::Shown);
}

fn remove(window: HWND, key: u32, reason: CloseReason) {
  if forget(window, key) {
    dispatch(key, NotificationEvent::Closed(reason));
  }
}

fn forget(window: HWND, key: u32) -> bool {
  let Some((uid, icon)) = LIVE.with(|live| live.borrow_mut().remove(key))
  else {
    return false;
  };
  let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
  data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
  data.hWnd = window;
  data.uID = uid;
  unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
  destroy(icon);
  true
}

fn balloon_event(window: HWND, uid: u32, event: u32) {
  let Some(outcome) = balloon_outcome(event) else {
    return;
  };
  let Some(key) = LIVE.with(|live| live.borrow().key(&uid)) else {
    return;
  };
  if is_terminal(&outcome) && !forget(window, key) {
    return;
  }
  for event in outcome_events(outcome) {
    dispatch(key, event);
  }
}

fn destroy(icon: Icon) {
  if icon.owned && !icon.handle.is_null() {
    unsafe { DestroyIcon(icon.handle) };
  }
}

fn default_icon() -> HICON {
  unsafe {
    let exe = LoadImageW(
      GetModuleHandleW(std::ptr::null()),
      std::ptr::without_provenance(DEFAULT_ICON_RESOURCE),
      IMAGE_ICON,
      0,
      0,
      LR_SHARED | LR_DEFAULTSIZE,
    );
    if !exe.is_null() {
      return exe;
    }
    LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
  }
}

fn icon_from_png(png: &[u8]) -> Option<HICON> {
  let mut image = decode_png(png)?;
  rgba_to_bgra(&mut image.pixels);
  let width = i32::try_from(image.width).ok()?;
  let height = i32::try_from(image.height).ok()?;
  unsafe {
    let mut header: BITMAPV5HEADER = std::mem::zeroed();
    header.bV5Size = std::mem::size_of::<BITMAPV5HEADER>() as u32;
    header.bV5Width = width;
    header.bV5Height = -height;
    header.bV5Planes = 1;
    header.bV5BitCount = 32;
    header.bV5Compression = BI_BITFIELDS;
    header.bV5RedMask = 0x00FF_0000;
    header.bV5GreenMask = 0x0000_FF00;
    header.bV5BlueMask = 0x0000_00FF;
    header.bV5AlphaMask = 0xFF00_0000;
    let screen = GetDC(std::ptr::null_mut());
    let mut bits: *mut c_void = std::ptr::null_mut();
    let color = CreateDIBSection(
      screen,
      (&raw const header).cast::<BITMAPINFO>(),
      DIB_RGB_COLORS,
      &mut bits,
      std::ptr::null_mut(),
      0,
    );
    let mask = CreateBitmap(width, height, 1, 1, std::ptr::null());
    ReleaseDC(std::ptr::null_mut(), screen);
    let mut icon: HICON = std::ptr::null_mut();
    if !color.is_null() && !bits.is_null() {
      std::ptr::copy_nonoverlapping(
        image.pixels.as_ptr(),
        bits.cast::<u8>(),
        image.pixels.len(),
      );
      let info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
      };
      icon = CreateIconIndirect(&info);
    }
    if !color.is_null() {
      DeleteObject(color);
    }
    if !mask.is_null() {
      DeleteObject(mask);
    }
    (!icon.is_null()).then_some(icon)
  }
}

#[cfg(test)]
mod tests {
  use std::collections::HashMap;
  use std::sync::mpsc::{channel, Receiver};
  use std::sync::{Mutex, OnceLock};
  use std::time::Duration;

  use windows_sys::Win32::Foundation::HWND;
  use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

  use super::super::logic::balloon;
  use super::{WINDOW, WM_BALLOON};
  use crate::{
    CloseReason, Notification, NotificationEvent, NotificationHandle,
  };

  fn uids() -> &'static Mutex<HashMap<u32, u32>> {
    static UIDS: OnceLock<Mutex<HashMap<u32, u32>>> = OnceLock::new();
    UIDS.get_or_init(Default::default)
  }

  pub(super) fn record(key: u32, uid: u32) {
    uids().lock().unwrap().insert(key, uid);
  }

  fn show(
    notification: Notification,
  ) -> (NotificationHandle, Receiver<NotificationEvent>) {
    let (tx, events) = channel();
    let tx = Mutex::new(tx);
    let handle = notification.on_event(move |event| {
      let _ = tx.lock().unwrap().send(event);
    });
    assert_ne!(handle.id(), 0);
    (handle, events)
  }

  fn next(events: &Receiver<NotificationEvent>) -> NotificationEvent {
    events
      .recv_timeout(Duration::from_secs(5))
      .expect("notification event")
  }

  fn quiet(events: &Receiver<NotificationEvent>) {
    if let Ok(event) = events.recv_timeout(Duration::from_millis(300)) {
      panic!("unexpected event {event:?}");
    }
  }

  fn shell_event(handle: &NotificationHandle, event: u32) {
    let uid = uids().lock().unwrap()[&handle.id()];
    let window = WINDOW.load(std::sync::atomic::Ordering::SeqCst);
    unsafe {
      PostMessageW(window as HWND, WM_BALLOON, uid as usize, event as isize)
    };
  }

  #[test]
  fn shell_events_are_reported_once_and_end_in_closed() {
    let (clicked, events) = show(Notification::new("click").body("b"));
    assert!(matches!(next(&events), NotificationEvent::Shown));
    shell_event(&clicked, balloon::SHOW);
    shell_event(&clicked, balloon::USER_CLICK);
    shell_event(&clicked, balloon::HIDE);
    assert!(matches!(next(&events), NotificationEvent::Clicked));
    assert!(matches!(
      next(&events),
      NotificationEvent::Closed(CloseReason::Dismissed)
    ));
    quiet(&events);

    let (expired, events) = show(Notification::new("expire").body("b"));
    assert!(matches!(next(&events), NotificationEvent::Shown));
    shell_event(&expired, balloon::TIMEOUT);
    assert!(matches!(
      next(&events),
      NotificationEvent::Closed(CloseReason::Unknown)
    ));
    expired.close();
    quiet(&events);
  }

  #[test]
  fn notification_permission_is_granted_for_balloons() {
    let (tx, statuses) = channel();
    let tx = Mutex::new(tx);
    crate::request_permission(crate::PermissionKind::Notifications, move |s| {
      let thread = std::thread::current().name().map(String::from);
      let _ = tx.lock().unwrap().send((s, thread));
    });
    let (status, thread) = statuses
      .recv_timeout(Duration::from_secs(5))
      .expect("permission");
    assert_eq!(status, crate::PermissionStatus::Granted);
    assert_eq!(thread.as_deref(), Some("laufey-notification-events"));
  }

  #[test]
  fn unregistered_app_id_uses_balloons() {
    let app_id = format!("dev.laufey.unregistered.{}", std::process::id());
    assert!(!super::toast::registered(&app_id));
  }

  #[test]
  fn tag_replaces_the_previous_balloon() {
    let (_first, first) = show(Notification::new("one").tag("build"));
    assert!(matches!(next(&first), NotificationEvent::Shown));
    let (second_handle, second) = show(Notification::new("two").tag("build"));
    assert!(matches!(
      next(&first),
      NotificationEvent::Closed(CloseReason::Closed)
    ));
    assert!(matches!(next(&second), NotificationEvent::Shown));
    quiet(&first);
    second_handle.close();
    assert!(matches!(
      next(&second),
      NotificationEvent::Closed(CloseReason::Closed)
    ));
  }

  #[test]
  fn balloon_is_shown_and_closed_on_the_dispatch_thread() {
    let (tx, events) = channel();
    let tx = Mutex::new(tx);
    let handle =
      Notification::new("laufey")
        .body("balloon")
        .on_event(move |event| {
          let thread = std::thread::current().name().map(String::from);
          let _ = tx.lock().unwrap().send((event, thread));
        });
    assert_ne!(handle.id(), 0);
    let (event, thread) =
      events.recv_timeout(Duration::from_secs(5)).expect("Shown");
    assert!(matches!(event, NotificationEvent::Shown), "{event:?}");
    assert_eq!(thread.as_deref(), Some("laufey-notification-events"));

    handle.close();
    let (event, _) =
      events.recv_timeout(Duration::from_secs(5)).expect("Closed");
    assert!(
      matches!(event, NotificationEvent::Closed(CloseReason::Closed)),
      "{event:?}"
    );
    assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
  }
}
