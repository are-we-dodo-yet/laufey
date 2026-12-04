use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM, NativeMethod};

use super::{dispatch, PermissionCallback};
use crate::{CloseReason, Notification, NotificationEvent, PermissionStatus};

const CLASS: &str = "dev.laufey.android.Notifications";

const SHOWN: jint = 0;
const CLICKED: jint = 1;
const CLOSED: jint = 2;
const DISMISSED: jint = 3;
const ERROR: jint = 4;

struct Bridge {
  vm: JavaVM,
  class: GlobalRef,
}

fn bridge() -> Option<&'static Bridge> {
  static BRIDGE: OnceLock<Option<Bridge>> = OnceLock::new();
  BRIDGE.get_or_init(connect).as_ref()
}

fn connect() -> Option<Bridge> {
  let vm = crate::android::java_vm()?;
  let context = crate::android::context()?;
  let vm = unsafe { JavaVM::from_raw(vm.as_ptr().cast()) }.ok()?;
  let class = {
    let mut env = vm.attach_current_thread_as_daemon().ok()?;
    let result = env.with_local_frame(16, |env| {
      let context = unsafe { JObject::from_raw(context.as_ptr().cast()) };
      let loader = env
        .call_method(
          &context,
          "getClassLoader",
          "()Ljava/lang/ClassLoader;",
          &[],
        )?
        .l()?;
      let name = env.new_string(CLASS)?;
      let class = env
        .call_method(
          &loader,
          "loadClass",
          "(Ljava/lang/String;)Ljava/lang/Class;",
          &[(&name).into()],
        )?
        .l()?;
      let class = JClass::from(class);
      env.register_native_methods(
        &class,
        &[
          NativeMethod {
            name: "nativeEvent".into(),
            sig: "(IILjava/lang/String;)V".into(),
            fn_ptr: native_event as *mut c_void,
          },
          NativeMethod {
            name: "nativePermission".into(),
            sig: "(JI)V".into(),
            fn_ptr: native_permission as *mut c_void,
          },
        ],
      )?;
      env.new_global_ref(class)
    });
    settle(&env, result)?
  };
  Some(Bridge { vm, class })
}

fn settle<T>(env: &JNIEnv, result: jni::errors::Result<T>) -> Option<T> {
  if result.is_err() && env.exception_check().unwrap_or(false) {
    let _ = env.exception_describe();
    let _ = env.exception_clear();
  }
  result.ok()
}

fn call(
  f: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<()>,
) -> bool {
  let Some(bridge) = bridge() else {
    return false;
  };
  let Ok(mut env) = bridge.vm.attach_current_thread_as_daemon() else {
    return false;
  };
  let class: &JClass = bridge.class.as_obj().into();
  let result = env.with_local_frame(16, |env| f(env, class));
  settle(&env, result).is_some()
}

fn pending() -> MutexGuard<'static, HashMap<jlong, PermissionCallback>> {
  static PENDING: OnceLock<Mutex<HashMap<jlong, PermissionCallback>>> =
    OnceLock::new();
  PENDING
    .get_or_init(Default::default)
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

pub(super) fn submit(key: u32, notification: Notification) -> bool {
  call(|env, class| {
    let title = env.new_string(&notification.title)?;
    let body = env.new_string(notification.body.as_deref().unwrap_or(""))?;
    let tag = env.new_string(notification.tag.as_deref().unwrap_or(""))?;
    let icon = match &notification.icon {
      Some(png) => JObject::from(env.byte_array_from_slice(png)?),
      None => JObject::null(),
    };
    env.call_static_method(
      class,
      "show",
      "(ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;ZZ[B)V",
      &[
        JValue::Int(key as jint),
        (&title).into(),
        (&body).into(),
        (&tag).into(),
        JValue::Bool(u8::from(notification.silent == Some(true))),
        JValue::Bool(u8::from(notification.require_interaction == Some(true))),
        (&icon).into(),
      ],
    )?;
    Ok(())
  })
}

pub(super) fn close(key: u32) {
  dispatch(key, NotificationEvent::Closed(CloseReason::Closed));
  call(|env, class| {
    env.call_static_method(
      class,
      "close",
      "(I)V",
      &[JValue::Int(key as jint)],
    )?;
    Ok(())
  });
}

pub(super) fn permission(request: bool, callback: PermissionCallback) {
  static NEXT_TOKEN: AtomicI64 = AtomicI64::new(1);
  let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
  pending().insert(token, callback);
  let sent = call(|env, class| {
    env.call_static_method(
      class,
      "permission",
      "(ZJ)V",
      &[JValue::Bool(u8::from(request)), JValue::Long(token)],
    )?;
    Ok(())
  });
  if !sent {
    let callback = pending().remove(&token);
    if let Some(callback) = callback {
      callback(PermissionStatus::Unsupported);
    }
  }
}

extern "system" fn native_event(
  mut env: JNIEnv,
  _class: JClass,
  key: jint,
  event: jint,
  detail: JString,
) {
  let detail = if detail.is_null() {
    String::new()
  } else {
    env
      .get_string(&detail)
      .map(String::from)
      .unwrap_or_default()
  };
  let event = match event {
    SHOWN => NotificationEvent::Shown,
    CLICKED => NotificationEvent::Clicked,
    CLOSED => NotificationEvent::Closed(CloseReason::Closed),
    DISMISSED => NotificationEvent::Closed(CloseReason::Dismissed),
    ERROR => NotificationEvent::Error(detail),
    _ => return,
  };
  dispatch(key as u32, event);
}

extern "system" fn native_permission(
  _env: JNIEnv,
  _class: JClass,
  token: jlong,
  status: jint,
) {
  let callback = pending().remove(&token);
  if let Some(callback) = callback {
    callback(match status {
      0 => PermissionStatus::Granted,
      1 => PermissionStatus::Denied,
      2 => PermissionStatus::Prompt,
      _ => PermissionStatus::Unsupported,
    });
  }
}
