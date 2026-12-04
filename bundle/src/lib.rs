// Copyright 2025 Divy Srivastava. All rights reserved. MIT license.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
  Linux,
  MacOs,
  Windows,
  Android,
}

impl Os {
  #[cfg(target_os = "windows")]
  pub const HOST: Os = Os::Windows;
  #[cfg(target_os = "macos")]
  pub const HOST: Os = Os::MacOs;
  #[cfg(target_os = "android")]
  pub const HOST: Os = Os::Android;
  #[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "android"
  )))]
  pub const HOST: Os = Os::Linux;
}

pub const ANDROID_RUNTIME_META_DATA: &str = "dev.laufey.runtime";

pub fn android_abi(target: &str) -> Option<&'static str> {
  match target {
    "aarch64-linux-android" => Some("arm64-v8a"),
    "x86_64-linux-android" => Some("x86_64"),
    "armv7-linux-androideabi" => Some("armeabi-v7a"),
    "i686-linux-android" => Some("x86"),
    _ => None,
  }
}

pub fn colocated_runtime_file_name(exe_file_name: &str, os: Os) -> String {
  match os {
    Os::Windows => {
      let stem = exe_file_name
        .len()
        .checked_sub(4)
        .filter(|&dot| {
          dot > 0
            && exe_file_name.is_char_boundary(dot)
            && exe_file_name[dot..].eq_ignore_ascii_case(".exe")
        })
        .map_or(exe_file_name, |dot| &exe_file_name[..dot]);
      format!("{stem}.dll")
    }
    Os::MacOs => format!("{exe_file_name}.dylib"),
    Os::Linux => format!("{exe_file_name}.so"),
    Os::Android => format!("lib{exe_file_name}.so"),
  }
}

pub fn unwrapped_executable_names(exe_file_name: &str) -> Vec<&str> {
  let mut names = vec![exe_file_name];
  let mut name = exe_file_name;
  while let Some(inner) = name
    .strip_prefix('.')
    .map(|rest| rest.trim_end_matches('_'))
    .and_then(|rest| rest.strip_suffix("-wrapped"))
    .filter(|inner| !inner.is_empty())
  {
    names.push(inner);
    name = inner;
  }
  names
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn nix_wrappers_unwrap_recursively() {
    assert_eq!(unwrapped_executable_names("app"), ["app"]);
    assert_eq!(
      unwrapped_executable_names(".app-wrapped"),
      [".app-wrapped", "app"]
    );
    assert_eq!(
      unwrapped_executable_names(".app-wrapped__"),
      [".app-wrapped__", "app"]
    );
    assert_eq!(
      unwrapped_executable_names("..app-wrapped-wrapped"),
      ["..app-wrapped-wrapped", ".app-wrapped", "app"]
    );
    assert_eq!(
      unwrapped_executable_names("..My.App-2.9-wrapped_-wrapped"),
      [
        "..My.App-2.9-wrapped_-wrapped",
        ".My.App-2.9-wrapped_",
        "My.App-2.9"
      ]
    );
    assert_eq!(unwrapped_executable_names(".hidden"), [".hidden"]);
    assert_eq!(unwrapped_executable_names(".-wrapped"), [".-wrapped"]);
    assert_eq!(unwrapped_executable_names("app-wrapped"), ["app-wrapped"]);
  }

  #[test]
  fn unix_names_keep_every_dot() {
    assert_eq!(
      colocated_runtime_file_name("MyApp-2.9.2", Os::Linux),
      "MyApp-2.9.2.so"
    );
    assert_eq!(
      colocated_runtime_file_name("myapp.so", Os::Linux),
      "myapp.so.so"
    );
    assert_eq!(
      colocated_runtime_file_name(".hidden", Os::Linux),
      ".hidden.so"
    );
    assert_eq!(
      colocated_runtime_file_name("laufey", Os::MacOs),
      "laufey.dylib"
    );
    assert_eq!(
      colocated_runtime_file_name("My.App", Os::MacOs),
      "My.App.dylib"
    );
  }

  #[test]
  fn android_runtime_is_a_lib_prefixed_library() {
    assert_eq!(
      colocated_runtime_file_name("android_hello", Os::Android),
      "libandroid_hello.so"
    );
  }

  #[test]
  fn android_abis_follow_the_rust_target() {
    assert_eq!(android_abi("aarch64-linux-android"), Some("arm64-v8a"));
    assert_eq!(android_abi("x86_64-linux-android"), Some("x86_64"));
    assert_eq!(android_abi("x86_64-unknown-linux-gnu"), None);
  }

  #[test]
  fn windows_strips_only_exe() {
    assert_eq!(
      colocated_runtime_file_name("MyApp.exe", Os::Windows),
      "MyApp.dll"
    );
    assert_eq!(
      colocated_runtime_file_name("MyApp-2.9.2.EXE", Os::Windows),
      "MyApp-2.9.2.dll"
    );
    assert_eq!(
      colocated_runtime_file_name("MyApp-2.9.2", Os::Windows),
      "MyApp-2.9.2.dll"
    );
    assert_eq!(colocated_runtime_file_name(".exe", Os::Windows), ".exe.dll");
    assert_eq!(
      colocated_runtime_file_name("caf\u{e9}.exe", Os::Windows),
      "caf\u{e9}.dll"
    );
  }
}
