use std::cell::RefCell;
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

use windows::core::{IInspectable, Interface, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Com::{
  CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::{
  FOLDERID_AppsFolder, IShellItem, SHCreateItemInKnownFolder,
  SetCurrentProcessExplicitAppUserModelID, KF_FLAG_DEFAULT,
};
use windows::UI::Notifications::{
  NotificationSetting, ToastActivatedEventArgs, ToastDismissedEventArgs,
  ToastFailedEventArgs, ToastNotification, ToastNotificationManager,
  ToastNotifier,
};

use super::dispatch;
use super::logic::toast::{self as logic, Choice, Setting};
use super::logic::Registry;
use crate::{CloseReason, Notification, NotificationEvent, PermissionStatus};

const GROUP: &str = "laufey";
const IDENTITY_TIMEOUT: Duration = Duration::from_secs(2);

pub(super) enum Backend {
  Balloon,
  Toast(Toasts),
  Disabled(String),
}

pub(super) struct Toasts {
  app_id: HSTRING,
  notifier: ToastNotifier,
}

thread_local! {
  static LIVE: RefCell<Registry<String, ToastNotification>> =
    RefCell::new(Registry::default());
}

pub(crate) fn app_identity() -> Option<&'static str> {
  static IDENTITY: OnceLock<Option<String>> = OnceLock::new();
  IDENTITY
    .get_or_init(|| {
      let app_id = std::env::var("LAUFEY_APP_ID")
        .ok()
        .filter(|id| !id.is_empty())?;
      if !registered(&app_id) {
        return None;
      }
      unsafe {
        SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(&app_id))
      }
      .ok()?;
      Some(app_id)
    })
    .as_deref()
}

pub(super) fn registered(app_id: &str) -> bool {
  let (found_tx, found) = mpsc::channel();
  let app_id = app_id.to_owned();
  let spawned = std::thread::Builder::new()
    .name("laufey-app-identity".into())
    .spawn(move || {
      let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
      let item = unsafe {
        SHCreateItemInKnownFolder::<_, IShellItem>(
          &FOLDERID_AppsFolder,
          KF_FLAG_DEFAULT,
          &HSTRING::from(app_id),
        )
      };
      let _ = found_tx.send(item.is_ok());
      drop(item);
      if initialized.is_ok() {
        unsafe { CoUninitialize() };
      }
    });
  spawned.is_ok() && found.recv_timeout(IDENTITY_TIMEOUT).unwrap_or(false)
}

pub(super) fn init_thread() {
  let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

impl Backend {
  pub(super) fn open() -> Backend {
    match app_identity() {
      Some(app_id) => Backend::for_app_id(app_id),
      None => Backend::Balloon,
    }
  }

  pub(super) fn for_app_id(app_id: &str) -> Backend {
    let app_id = HSTRING::from(app_id);
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app_id);
    let setting = match &notifier {
      Ok(notifier) => setting(notifier),
      Err(_) => Setting::Unreadable,
    };
    match (logic::choose(true, notifier.is_ok(), setting), notifier) {
      (Choice::Toast, Ok(notifier)) => {
        Backend::Toast(Toasts { app_id, notifier })
      }
      (Choice::Disabled(reason), _) => Backend::Disabled(reason),
      _ => Backend::Balloon,
    }
  }

  pub(super) fn permission(&self) -> PermissionStatus {
    match self {
      Backend::Balloon => PermissionStatus::Granted,
      Backend::Disabled(_) => PermissionStatus::Denied,
      Backend::Toast(toasts) => match setting(&toasts.notifier) {
        Setting::Enabled => PermissionStatus::Granted,
        Setting::Disabled(_) => PermissionStatus::Denied,
        Setting::Unreadable => PermissionStatus::Unsupported,
      },
    }
  }
}

fn setting(notifier: &ToastNotifier) -> Setting {
  match notifier.Setting() {
    Ok(NotificationSetting::Enabled) => Setting::Enabled,
    Ok(NotificationSetting::DisabledForApplication) => {
      Setting::Disabled("disabled for this app".into())
    }
    Ok(NotificationSetting::DisabledForUser) => {
      Setting::Disabled("disabled for this user".into())
    }
    Ok(NotificationSetting::DisabledByGroupPolicy) => {
      Setting::Disabled("disabled by group policy".into())
    }
    Ok(NotificationSetting::DisabledByManifest) => {
      Setting::Disabled("disabled by the app manifest".into())
    }
    Ok(_) => Setting::Disabled("disabled".into()),
    Err(_) => Setting::Unreadable,
  }
}

impl Toasts {
  pub(super) fn show(&self, key: u32, notification: &Notification) {
    let tag = logic::tag(key, notification.tag.as_deref());
    let replaced = LIVE.with(|live| {
      let mut live = live.borrow_mut();
      let old = live.key(&tag)?;
      live.remove(old);
      Some(old)
    });
    if let Some(old) = replaced {
      dispatch(old, NotificationEvent::Closed(CloseReason::Closed));
    }
    match self.post(key, &tag, notification) {
      Ok(toast) => {
        LIVE.with(|live| live.borrow_mut().insert(key, tag, None, toast));
        dispatch(key, NotificationEvent::Shown);
      }
      Err(error) => dispatch(
        key,
        NotificationEvent::Error(format!("toast notification: {error}")),
      ),
    }
  }

  fn post(
    &self,
    key: u32,
    tag: &str,
    notification: &Notification,
  ) -> windows::core::Result<ToastNotification> {
    let image = notification.icon.as_deref().and_then(icon_uri);
    let document = XmlDocument::new()?;
    document
      .LoadXml(&HSTRING::from(logic::xml(notification, image.as_deref())))?;
    let toast = ToastNotification::CreateToastNotification(&document)?;
    toast.SetTag(&HSTRING::from(tag))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    toast.Activated(
      &TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, args| {
          let arguments = args
            .as_ref()
            .and_then(|args| args.cast::<ToastActivatedEventArgs>().ok())
            .and_then(|args| args.Arguments().ok())
            .map(|arguments| arguments.to_string_lossy())
            .unwrap_or_default();
          for event in logic::activated(&arguments) {
            dispatch(key, event);
          }
          super::windows::forget_toast(key);
          Ok(())
        },
      ),
    )?;
    toast.Dismissed(&TypedEventHandler::<
      ToastNotification,
      ToastDismissedEventArgs,
    >::new(move |_, args| {
      let reason = args
        .as_ref()
        .and_then(|args| args.Reason().ok())
        .map_or(-1, |reason| reason.0);
      dispatch(key, logic::dismissed(reason));
      super::windows::forget_toast(key);
      Ok(())
    }))?;
    toast.Failed(&TypedEventHandler::<
      ToastNotification,
      ToastFailedEventArgs,
    >::new(move |_, args| {
      let code = args
        .as_ref()
        .and_then(|args| args.ErrorCode().ok())
        .map_or(0, |code| code.0);
      dispatch(
        key,
        NotificationEvent::Error(format!(
          "toast notification failed: 0x{code:08x}"
        )),
      );
      super::windows::forget_toast(key);
      Ok(())
    }))?;
    self.notifier.Show(&toast)?;
    Ok(toast)
  }

  pub(super) fn close(&self, key: u32) -> bool {
    let Some((tag, toast)) = LIVE.with(|live| live.borrow_mut().remove(key))
    else {
      return false;
    };
    let _ = self.notifier.Hide(&toast);
    if let Ok(history) = ToastNotificationManager::History() {
      let _ = history.RemoveGroupedTagWithId(
        &HSTRING::from(tag),
        &HSTRING::from(GROUP),
        &self.app_id,
      );
    }
    dispatch(key, NotificationEvent::Closed(CloseReason::Closed));
    true
  }
}

pub(super) fn forget(key: u32) {
  LIVE.with(|live| live.borrow_mut().remove(key));
}

fn icon_uri(png: &[u8]) -> Option<String> {
  let directory = std::env::temp_dir().join("laufey-notification-icons");
  std::fs::create_dir_all(&directory).ok()?;
  let path = directory.join(logic::icon_file_name(png));
  if !path.exists() {
    let partial = path.with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&partial, png).ok()?;
    if std::fs::rename(&partial, &path).is_err() {
      let _ = std::fs::remove_file(&partial);
      if !path.exists() {
        return None;
      }
    }
  }
  Some(logic::file_uri(path.to_str()?))
}
