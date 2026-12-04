use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread};
use objc2_foundation::{
  NSArray, NSBundle, NSError, NSObject, NSObjectProtocol, NSSet, NSString,
  NSURL,
};
use objc2_user_notifications::{
  UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent,
  UNNotification, UNNotificationAction, UNNotificationActionOptions,
  UNNotificationAttachment, UNNotificationCategory,
  UNNotificationCategoryOptions, UNNotificationDefaultActionIdentifier,
  UNNotificationDismissActionIdentifier, UNNotificationPresentationOptions,
  UNNotificationRequest, UNNotificationResponse, UNNotificationSettings,
  UNNotificationSound, UNUserNotificationCenter,
  UNUserNotificationCenterDelegate,
};

use super::logic::{
  category_key, is_terminal, outcome_events, request_identifier,
  response_outcome, Registry,
};
use super::{dispatch, PermissionCallback};
use crate::{
  CloseReason, Notification, NotificationAction, NotificationEvent,
  PermissionStatus,
};

#[derive(Default)]
struct State {
  live: Registry<String, ()>,
  categories: HashMap<String, Retained<UNNotificationCategory>>,
  delegate: Option<Retained<Delegate>>,
}

thread_local! {
  static STATE: RefCell<State> = RefCell::new(State::default());
}

define_class!(
  #[unsafe(super(NSObject))]
  #[name = "LaufeyNotificationDelegate"]
  struct Delegate;

  unsafe impl NSObjectProtocol for Delegate {}

  unsafe impl UNUserNotificationCenterDelegate for Delegate {
    #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
    fn will_present(
      &self,
      _center: &UNUserNotificationCenter,
      _notification: &UNNotification,
      completion_handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
    ) {
      completion_handler.call((UNNotificationPresentationOptions::Banner
        | UNNotificationPresentationOptions::Sound
        | UNNotificationPresentationOptions::Badge,));
    }

    #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
    fn did_receive(
      &self,
      _center: &UNUserNotificationCenter,
      response: &UNNotificationResponse,
      completion_handler: &DynBlock<dyn Fn()>,
    ) {
      let identifier =
        response.notification().request().identifier().to_string();
      let action = response.actionIdentifier().to_string();
      DispatchQueue::main().exec_async(move || respond(&identifier, &action));
      completion_handler.call(());
    }
  }
);

impl Delegate {
  fn new() -> Retained<Self> {
    let this = Self::alloc().set_ivars(());
    unsafe { msg_send![super(this), init] }
  }
}

pub(super) fn submit(key: u32, notification: Notification) -> bool {
  DispatchQueue::main().exec_async(move || show(key, notification));
  true
}

pub(super) fn close(key: u32) {
  DispatchQueue::main().exec_async(move || close_on_main(key));
}

fn process_is_bundled() -> bool {
  let bundle = NSBundle::mainBundle();
  bundle.bundleIdentifier().is_some()
    && bundle.bundlePath().to_string().ends_with(".app")
}

fn show(key: u32, notification: Notification) {
  if !process_is_bundled() {
    return dispatch(
      key,
      NotificationEvent::Error(
        "notifications need a bundled .app with a CFBundleIdentifier".into(),
      ),
    );
  }
  let center = UNUserNotificationCenter::currentNotificationCenter();
  ensure_delegate(&center);

  let identifier = request_identifier(key, notification.tag.as_deref());
  let replaced = STATE.with(|state| {
    let mut state = state.borrow_mut();
    let old = state.live.key(&identifier)?;
    state.live.remove(old);
    Some(old)
  });
  if let Some(old) = replaced {
    dispatch(old, NotificationEvent::Closed(CloseReason::Closed));
  }

  let content = UNMutableNotificationContent::new();
  content.setTitle(&NSString::from_str(&notification.title));
  content.setBody(&NSString::from_str(
    notification.body.as_deref().unwrap_or(""),
  ));
  if notification.silent != Some(true) {
    content.setSound(Some(&UNNotificationSound::defaultSound()));
  }
  if let Some(category) = register_category(&center, &notification.actions) {
    content.setCategoryIdentifier(&category);
  }
  let icon = notification
    .icon
    .as_deref()
    .and_then(|png| attach_icon(&content, key, png));

  let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
    &NSString::from_str(&identifier),
    &content,
    None,
  );
  STATE.with(|state| state.borrow_mut().live.insert(key, identifier, None, ()));
  let completion = RcBlock::new(move |error: *mut NSError| {
    let Some(error) = (unsafe { error.as_ref() }) else {
      return dispatch(key, NotificationEvent::Shown);
    };
    if let Some(path) = &icon {
      let _ = std::fs::remove_file(path);
    }
    DispatchQueue::main().exec_async(move || {
      STATE.with(|state| state.borrow_mut().live.remove(key));
    });
    dispatch(
      key,
      NotificationEvent::Error(error.localizedDescription().to_string()),
    );
  });
  center
    .addNotificationRequest_withCompletionHandler(&request, Some(&completion));
}

fn close_on_main(key: u32) {
  let Some((identifier, ())) =
    STATE.with(|state| state.borrow_mut().live.remove(key))
  else {
    return;
  };
  let center = UNUserNotificationCenter::currentNotificationCenter();
  let identifiers =
    NSArray::from_retained_slice(&[NSString::from_str(&identifier)]);
  center.removeDeliveredNotificationsWithIdentifiers(&identifiers);
  center.removePendingNotificationRequestsWithIdentifiers(&identifiers);
  dispatch(key, NotificationEvent::Closed(CloseReason::Closed));
}

fn respond(identifier: &str, action: &str) {
  let identifier = identifier.to_owned();
  let Some(key) = STATE.with(|state| state.borrow().live.key(&identifier))
  else {
    return;
  };
  let (default_action, dismiss_action) = unsafe {
    (
      UNNotificationDefaultActionIdentifier.to_string(),
      UNNotificationDismissActionIdentifier.to_string(),
    )
  };
  let outcome = response_outcome(action, &default_action, &dismiss_action);
  if is_terminal(&outcome) {
    STATE.with(|state| state.borrow_mut().live.remove(key));
  }
  for event in outcome_events(outcome) {
    dispatch(key, event);
  }
}

fn ensure_delegate(center: &UNUserNotificationCenter) {
  let missing = STATE.with(|state| state.borrow().delegate.is_none());
  if !missing {
    return;
  }
  let delegate = Delegate::new();
  center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
  STATE.with(|state| state.borrow_mut().delegate = Some(delegate));
}

fn register_category(
  center: &UNUserNotificationCenter,
  actions: &[NotificationAction],
) -> Option<Retained<NSString>> {
  let actions: Vec<NotificationAction> = actions
    .iter()
    .filter(|action| !action.id.is_empty() && !action.title.is_empty())
    .cloned()
    .collect();
  if actions.is_empty() {
    return None;
  }
  let key = category_key(&actions);
  if let Some(identifier) = STATE
    .with(|state| state.borrow().categories.get(&key).map(|c| c.identifier()))
  {
    return Some(identifier);
  }
  let count = STATE.with(|state| state.borrow().categories.len());
  let identifier = NSString::from_str(&format!("laufey.cat.{count}"));
  let buttons: Vec<Retained<UNNotificationAction>> = actions
    .iter()
    .map(|action| {
      UNNotificationAction::actionWithIdentifier_title_options(
        &NSString::from_str(&action.id),
        &NSString::from_str(&action.title),
        UNNotificationActionOptions::Foreground,
      )
    })
    .collect();
  let category =
    UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
      &identifier,
      &NSArray::from_retained_slice(&buttons),
      &NSArray::new(),
      UNNotificationCategoryOptions::CustomDismissAction,
    );
  let all: Vec<Retained<UNNotificationCategory>> = STATE.with(|state| {
    let mut state = state.borrow_mut();
    state.categories.insert(key, category);
    state.categories.values().cloned().collect()
  });
  center.setNotificationCategories(&NSSet::from_retained_slice(&all));
  Some(identifier)
}

fn attach_icon(
  content: &UNMutableNotificationContent,
  key: u32,
  png: &[u8],
) -> Option<PathBuf> {
  let path = std::env::temp_dir().join(format!(
    "laufey-notification-{}-{key}.png",
    std::process::id()
  ));
  std::fs::write(&path, png).ok()?;
  let attached = path.to_str().and_then(|file| {
    let url = NSURL::fileURLWithPath(&NSString::from_str(file));
    unsafe {
      UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(
        &NSString::from_str("icon"),
        &url,
        None,
      )
    }
    .ok()
  });
  match attached {
    Some(attachment) => {
      content.setAttachments(&NSArray::from_retained_slice(&[attachment]));
      Some(path)
    }
    None => {
      let _ = std::fs::remove_file(&path);
      None
    }
  }
}

pub(super) fn permission(request: bool, callback: PermissionCallback) {
  if !process_is_bundled() {
    return on_main(callback, PermissionStatus::Unsupported);
  }
  let callback = Arc::new(Mutex::new(Some(callback)));
  let center = UNUserNotificationCenter::currentNotificationCenter();
  if !request {
    return center.getNotificationSettingsWithCompletionHandler(
      &settings_block(callback, true),
    );
  }
  let settings_center = center.clone();
  let requested = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
    settings_center.getNotificationSettingsWithCompletionHandler(
      &settings_block(callback.clone(), granted.as_bool()),
    );
  });
  center.requestAuthorizationWithOptions_completionHandler(
    UNAuthorizationOptions::Alert
      | UNAuthorizationOptions::Sound
      | UNAuthorizationOptions::Badge,
    &requested,
  );
}

fn settings_block(
  callback: Arc<Mutex<Option<PermissionCallback>>>,
  granted: bool,
) -> RcBlock<dyn Fn(NonNull<UNNotificationSettings>)> {
  RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
    let status = unsafe { settings.as_ref() }.authorizationStatus();
    let status = if !granted && status == UNAuthorizationStatus::NotDetermined {
      PermissionStatus::Denied
    } else {
      permission_status(status)
    };
    let callback = callback.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(callback) = callback {
      on_main(callback, status);
    }
  })
}

fn permission_status(status: UNAuthorizationStatus) -> PermissionStatus {
  match status {
    UNAuthorizationStatus::NotDetermined => PermissionStatus::Prompt,
    UNAuthorizationStatus::Denied => PermissionStatus::Denied,
    UNAuthorizationStatus::Authorized
    | UNAuthorizationStatus::Provisional
    | UNAuthorizationStatus::Ephemeral => PermissionStatus::Granted,
    _ => PermissionStatus::Unsupported,
  }
}

fn on_main(callback: PermissionCallback, status: PermissionStatus) {
  DispatchQueue::main().exec_async(move || callback(status));
}
