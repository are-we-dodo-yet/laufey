use std::ffi::{c_int, c_void};
use std::ptr::NonNull;

use crate::{
  try_api, LAUFEY_PLATFORM_HANDLE_ANDROID_CONTEXT,
  LAUFEY_PLATFORM_HANDLE_JAVA_VM,
};

pub fn java_vm() -> Option<NonNull<c_void>> {
  handle(LAUFEY_PLATFORM_HANDLE_JAVA_VM)
}

pub fn context() -> Option<NonNull<c_void>> {
  handle(LAUFEY_PLATFORM_HANDLE_ANDROID_CONTEXT)
}

fn handle(kind: c_int) -> Option<NonNull<c_void>> {
  let api = try_api()?;
  let get = api.get_platform_handle?;
  NonNull::new(unsafe { get(api.backend_data, kind) })
}

pub(crate) fn initialize() {
  if let (Some(vm), Some(context)) = (java_vm(), context()) {
    unsafe {
      ndk_context::initialize_android_context(vm.as_ptr(), context.as_ptr())
    };
  }
}
