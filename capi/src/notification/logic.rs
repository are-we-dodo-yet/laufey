#[cfg(any(test, target_os = "macos", target_os = "windows"))]
use std::collections::HashMap;

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
use crate::{CloseReason, NotificationEvent};

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) struct Rgba {
  pub(crate) width: u32,
  pub(crate) height: u32,
  pub(crate) pixels: Vec<u8>,
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) fn decode_png(png: &[u8]) -> Option<Rgba> {
  let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
  decoder.set_transformations(png::Transformations::normalize_to_color8());
  let mut reader = decoder.read_info().ok()?;
  let mut pixels = vec![0; reader.output_buffer_size()?];
  let frame = reader.next_frame(&mut pixels).ok()?;
  let pixels = &pixels[..frame.buffer_size()];
  let pixels: Vec<u8> = match frame.color_type {
    png::ColorType::Rgba => pixels.to_vec(),
    png::ColorType::Rgb => pixels
      .as_chunks::<3>()
      .0
      .iter()
      .flat_map(|&[r, g, b]| [r, g, b, 255])
      .collect(),
    png::ColorType::GrayscaleAlpha => pixels
      .as_chunks::<2>()
      .0
      .iter()
      .flat_map(|&[v, a]| [v, v, v, a])
      .collect(),
    png::ColorType::Grayscale => {
      pixels.iter().flat_map(|&p| [p, p, p, 255]).collect()
    }
    png::ColorType::Indexed => return None,
  };
  Some(Rgba {
    width: frame.width,
    height: frame.height,
    pixels,
  })
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) fn rgba_to_bgra(pixels: &mut [u8]) {
  for pixel in pixels.as_chunks_mut::<4>().0 {
    pixel.swap(0, 2);
  }
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) fn utf16_field<const N: usize>(text: &str) -> [u16; N] {
  let mut field = [0u16; N];
  let mut len = 0;
  for unit in text.encode_utf16().take(N.saturating_sub(1)) {
    field[len] = unit;
    len += 1;
  }
  if len > 0 && (0xD800..0xDC00).contains(&field[len - 1]) {
    field[len - 1] = 0;
  }
  field
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) mod balloon {
  pub(crate) const SHOW: u32 = 0x0402;
  pub(crate) const HIDE: u32 = 0x0403;
  pub(crate) const TIMEOUT: u32 = 0x0404;
  pub(crate) const USER_CLICK: u32 = 0x0405;
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Outcome {
  Shown,
  Clicked,
  Action(String),
  Closed(CloseReason),
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) fn balloon_outcome(event: u32) -> Option<Outcome> {
  match event {
    balloon::SHOW => Some(Outcome::Shown),
    balloon::USER_CLICK => Some(Outcome::Clicked),
    balloon::HIDE | balloon::TIMEOUT => {
      Some(Outcome::Closed(CloseReason::Unknown))
    }
    _ => None,
  }
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn response_outcome(
  action: &str,
  default_action: &str,
  dismiss_action: &str,
) -> Outcome {
  if action == default_action {
    Outcome::Clicked
  } else if action == dismiss_action {
    Outcome::Closed(CloseReason::Dismissed)
  } else {
    Outcome::Action(action.to_owned())
  }
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub(crate) fn outcome_events(outcome: Outcome) -> Vec<NotificationEvent> {
  match outcome {
    Outcome::Shown => vec![NotificationEvent::Shown],
    Outcome::Clicked => vec![
      NotificationEvent::Clicked,
      NotificationEvent::Closed(CloseReason::Dismissed),
    ],
    Outcome::Action(action) => vec![
      NotificationEvent::Action(action),
      NotificationEvent::Closed(CloseReason::Dismissed),
    ],
    Outcome::Closed(reason) => vec![NotificationEvent::Closed(reason)],
  }
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub(crate) fn is_terminal(outcome: &Outcome) -> bool {
  !matches!(outcome, Outcome::Shown)
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn request_identifier(key: u32, tag: Option<&str>) -> String {
  match tag {
    Some(tag) if !tag.is_empty() => tag.to_owned(),
    _ => format!("laufey.notif.{key}"),
  }
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn category_key(actions: &[crate::NotificationAction]) -> String {
  let mut key = String::new();
  for action in actions {
    key.push_str(&action.id);
    key.push('\x1f');
    key.push_str(&action.title);
    key.push('\x1e');
  }
  key
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub(crate) struct Registry<Id, Entry> {
  entries: HashMap<u32, (Id, Option<String>, Entry)>,
  by_id: HashMap<Id, u32>,
  by_tag: HashMap<String, u32>,
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
impl<Id, Entry> Default for Registry<Id, Entry> {
  fn default() -> Self {
    Registry {
      entries: HashMap::new(),
      by_id: HashMap::new(),
      by_tag: HashMap::new(),
    }
  }
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
impl<Id: Clone + Eq + std::hash::Hash, Entry> Registry<Id, Entry> {
  #[cfg(any(test, target_os = "windows"))]
  pub(crate) fn tagged(&self, tag: Option<&str>) -> Option<u32> {
    self.by_tag.get(tag.filter(|tag| !tag.is_empty())?).copied()
  }

  pub(crate) fn insert(
    &mut self,
    key: u32,
    id: Id,
    tag: Option<&str>,
    entry: Entry,
  ) {
    let tag = tag.filter(|tag| !tag.is_empty()).map(str::to_owned);
    self.by_id.insert(id.clone(), key);
    if let Some(tag) = &tag {
      self.by_tag.insert(tag.clone(), key);
    }
    self.entries.insert(key, (id, tag, entry));
  }

  pub(crate) fn remove(&mut self, key: u32) -> Option<(Id, Entry)> {
    let (id, tag, entry) = self.entries.remove(&key)?;
    if self.by_id.get(&id) == Some(&key) {
      self.by_id.remove(&id);
    }
    if let Some(tag) = tag {
      if self.by_tag.get(&tag) == Some(&key) {
        self.by_tag.remove(&tag);
      }
    }
    Some((id, entry))
  }

  pub(crate) fn key(&self, id: &Id) -> Option<u32> {
    self.by_id.get(id).copied()
  }
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) mod toast {
  use crate::{CloseReason, Notification, NotificationEvent};

  const MAX_TAG: usize = 64;
  const MAX_ACTIONS: usize = 5;

  #[derive(Debug, PartialEq, Eq)]
  pub(crate) enum Setting {
    Enabled,
    Disabled(String),
    Unreadable,
  }

  #[derive(Debug, PartialEq, Eq)]
  pub(crate) enum Choice {
    Balloon,
    Toast,
    Disabled(String),
  }

  pub(crate) fn choose(
    registered_app_id: bool,
    notifier: bool,
    setting: Setting,
  ) -> Choice {
    if !registered_app_id || !notifier {
      return Choice::Balloon;
    }
    match setting {
      Setting::Enabled => Choice::Toast,
      Setting::Disabled(reason) => Choice::Disabled(reason),
      Setting::Unreadable => Choice::Balloon,
    }
  }

  pub(crate) fn tag(key: u32, tag: Option<&str>) -> String {
    match tag.filter(|tag| !tag.is_empty()) {
      Some(tag) if tag.encode_utf16().count() <= MAX_TAG => tag.to_owned(),
      Some(tag) => format!("laufey-{:016x}", fnv1a(tag.as_bytes())),
      None => format!("laufey-key-{key}"),
    }
  }

  pub(crate) fn icon_file_name(png: &[u8]) -> String {
    format!("{:016x}.png", fnv1a(png))
  }

  pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
      hash ^= u64::from(byte);
      hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
  }

  pub(crate) fn file_uri(path: &str) -> String {
    let mut uri = String::from("file:///");
    for byte in path.replace('\\', "/").bytes() {
      match byte {
        b'A'..=b'Z'
        | b'a'..=b'z'
        | b'0'..=b'9'
        | b'/'
        | b':'
        | b'-'
        | b'_'
        | b'.'
        | b'~' => uri.push(byte as char),
        _ => uri.push_str(&format!("%{byte:02X}")),
      }
    }
    uri
  }

  pub(crate) fn xml_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
      match c {
        '&' => escaped.push_str("&amp;"),
        '<' => escaped.push_str("&lt;"),
        '>' => escaped.push_str("&gt;"),
        '"' => escaped.push_str("&quot;"),
        '\'' => escaped.push_str("&apos;"),
        c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
        c => escaped.push(c),
      }
    }
    escaped
  }

  pub(crate) fn xml(
    notification: &Notification,
    image: Option<&str>,
  ) -> String {
    let actions: Vec<_> = notification
      .actions
      .iter()
      .filter(|action| !action.id.is_empty() && !action.title.is_empty())
      .take(MAX_ACTIONS)
      .collect();
    let reminder = notification.require_interaction == Some(true);
    let mut xml = String::from("<toast");
    if reminder {
      xml.push_str(" scenario=\"reminder\"");
    }
    xml.push_str("><visual><binding template=\"ToastGeneric\"><text>");
    xml.push_str(&xml_escape(&notification.title));
    xml.push_str("</text>");
    if let Some(body) = notification.body.as_deref().filter(|b| !b.is_empty()) {
      xml.push_str("<text>");
      xml.push_str(&xml_escape(body));
      xml.push_str("</text>");
    }
    if let Some(image) = image {
      xml.push_str("<image placement=\"appLogoOverride\" src=\"");
      xml.push_str(&xml_escape(image));
      xml.push_str("\"/>");
    }
    xml.push_str("</binding></visual>");
    if notification.silent == Some(true) {
      xml.push_str("<audio silent=\"true\"/>");
    }
    if !actions.is_empty() || reminder {
      xml.push_str("<actions>");
      for action in &actions {
        xml.push_str("<action activationType=\"foreground\" content=\"");
        xml.push_str(&xml_escape(&action.title));
        xml.push_str("\" arguments=\"");
        xml.push_str(&xml_escape(&action.id));
        xml.push_str("\"/>");
      }
      if actions.is_empty() {
        xml.push_str(
          "<action activationType=\"system\" arguments=\"dismiss\" content=\"\"/>",
        );
      }
      xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    xml
  }

  pub(crate) fn activated(arguments: &str) -> Vec<NotificationEvent> {
    let first = if arguments.is_empty() {
      NotificationEvent::Clicked
    } else {
      NotificationEvent::Action(arguments.to_owned())
    };
    vec![first, NotificationEvent::Closed(CloseReason::Dismissed)]
  }

  pub(crate) fn dismissed(reason: i32) -> NotificationEvent {
    NotificationEvent::Closed(match reason {
      0 => CloseReason::Dismissed,
      1 => CloseReason::Closed,
      2 => CloseReason::Expired,
      _ => CloseReason::Unknown,
    })
  }

  #[cfg(test)]
  mod tests {
    use super::*;

    #[test]
    fn chooses_toasts_only_for_a_registered_enabled_app_id() {
      assert_eq!(choose(true, true, Setting::Enabled), Choice::Toast);
      assert_eq!(choose(false, true, Setting::Enabled), Choice::Balloon);
      assert_eq!(choose(true, false, Setting::Enabled), Choice::Balloon);
      assert_eq!(choose(true, true, Setting::Unreadable), Choice::Balloon);
      assert_eq!(
        choose(true, true, Setting::Disabled("DisabledForUser".into())),
        Choice::Disabled("DisabledForUser".into())
      );
    }

    #[test]
    fn tags_fit_the_toast_limit() {
      assert_eq!(tag(7, None), "laufey-key-7");
      assert_eq!(tag(7, Some("")), "laufey-key-7");
      assert_eq!(tag(7, Some("build")), "build");
      let long = "x".repeat(65);
      let hashed = tag(7, Some(&long));
      assert!(hashed.starts_with("laufey-") && hashed.len() <= 64);
      assert_eq!(hashed, tag(8, Some(&long)));
      assert_ne!(hashed, tag(7, Some(&"y".repeat(65))));
    }

    #[test]
    fn icon_files_are_content_addressed() {
      assert_eq!(icon_file_name(b"a"), icon_file_name(b"a"));
      assert_ne!(icon_file_name(b"a"), icon_file_name(b"b"));
      assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
      assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn file_uris_are_percent_encoded() {
      assert_eq!(
        file_uri(r"C:\Users\A B\Temp\x#1.png"),
        "file:///C:/Users/A%20B/Temp/x%231.png"
      );
      assert_eq!(file_uri("C:/\u{e9}.png"), "file:///C:/%C3%A9.png");
    }

    #[test]
    fn xml_escapes_text_and_attributes() {
      let n = Notification::new("a <b> & \"c\"")
        .body("it's\u{1}")
        .action("go&", "Go \"now\"");
      let xml = xml(&n, Some("file:///C:/x&y.png"));
      assert_eq!(
        xml,
        "<toast><visual><binding template=\"ToastGeneric\">\
         <text>a &lt;b&gt; &amp; &quot;c&quot;</text>\
         <text>it&apos;s</text>\
         <image placement=\"appLogoOverride\" src=\"file:///C:/x&amp;y.png\"/>\
         </binding></visual>\
         <actions><action activationType=\"foreground\" \
         content=\"Go &quot;now&quot;\" arguments=\"go&amp;\"/></actions>\
         </toast>"
      );
    }

    #[test]
    fn xml_options() {
      let plain = xml(&Notification::new("t"), None);
      assert_eq!(
        plain,
        "<toast><visual><binding template=\"ToastGeneric\"><text>t</text>\
         </binding></visual></toast>"
      );
      let n = Notification::new("t")
        .silent(true)
        .require_interaction(true);
      let xml_text = xml(&n, None);
      assert!(xml_text.starts_with("<toast scenario=\"reminder\">"));
      assert!(xml_text.contains("<audio silent=\"true\"/>"));
      assert!(
        xml_text.contains("activationType=\"system\" arguments=\"dismiss\"")
      );
      let mut many = Notification::new("t");
      for i in 0..7 {
        many = many.action(format!("a{i}"), "A");
      }
      many = many.action("", "skipped");
      assert_eq!(xml(&many, None).matches("<action ").count(), 5);
    }

    #[test]
    fn activation_and_dismissal_end_in_one_close() {
      assert!(matches!(
        activated("")[..],
        [
          NotificationEvent::Clicked,
          NotificationEvent::Closed(CloseReason::Dismissed)
        ]
      ));
      assert!(matches!(
        &activated("retry")[..],
        [
          NotificationEvent::Action(a),
          NotificationEvent::Closed(CloseReason::Dismissed)
        ] if a == "retry"
      ));
      assert!(matches!(
        dismissed(0),
        NotificationEvent::Closed(CloseReason::Dismissed)
      ));
      assert!(matches!(
        dismissed(1),
        NotificationEvent::Closed(CloseReason::Closed)
      ));
      assert!(matches!(
        dismissed(2),
        NotificationEvent::Closed(CloseReason::Expired)
      ));
      assert!(matches!(
        dismissed(9),
        NotificationEvent::Closed(CloseReason::Unknown)
      ));
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::NotificationAction;

  #[cfg(any(target_os = "linux", target_os = "windows"))]
  fn encode_png(width: u32, color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
    let channels = match color {
      png::ColorType::Rgba => 4,
      png::ColorType::Rgb => 3,
      png::ColorType::GrayscaleAlpha => 2,
      _ => 1,
    };
    let height = pixels.len() as u32 / width / channels;
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    png
  }

  #[test]
  #[cfg(any(target_os = "linux", target_os = "windows"))]
  fn decodes_png_to_rgba() {
    let rgb = encode_png(2, png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]);
    let image = decode_png(&rgb).unwrap();
    assert_eq!((image.width, image.height), (2, 1));
    assert_eq!(image.pixels, [1, 2, 3, 255, 4, 5, 6, 255]);

    let gray = encode_png(1, png::ColorType::GrayscaleAlpha, &[7, 9, 8, 10]);
    let image = decode_png(&gray).unwrap();
    assert_eq!((image.width, image.height), (1, 2));
    assert_eq!(image.pixels, [7, 7, 7, 9, 8, 8, 8, 10]);

    assert!(decode_png(b"not a png").is_none());
  }

  #[test]
  fn converts_rgba_to_straight_bgra() {
    let mut pixels = [1, 2, 3, 4, 5, 6, 7, 8];
    rgba_to_bgra(&mut pixels);
    assert_eq!(pixels, [3, 2, 1, 4, 7, 6, 5, 8]);
  }

  #[test]
  fn utf16_fields_truncate_and_terminate() {
    assert_eq!(utf16_field::<4>("ab"), [97, 98, 0, 0]);
    assert_eq!(utf16_field::<4>("abcdef"), [97, 98, 99, 0]);
    let field = utf16_field::<4>("ab\u{1F600}");
    assert_eq!(field, [97, 98, 0, 0]);
    let field = utf16_field::<5>("ab\u{1F600}");
    assert_eq!(&field[..2], &[97, 98]);
    assert_eq!(&field[2..4], "\u{1F600}".encode_utf16().collect::<Vec<_>>());
    assert_eq!(field[4], 0);
    assert_eq!(utf16_field::<64>("").iter().filter(|&&u| u != 0).count(), 0);
  }

  #[test]
  fn balloon_events_map_to_outcomes() {
    assert_eq!(balloon_outcome(balloon::SHOW), Some(Outcome::Shown));
    assert_eq!(balloon_outcome(balloon::USER_CLICK), Some(Outcome::Clicked));
    assert_eq!(
      balloon_outcome(balloon::TIMEOUT),
      Some(Outcome::Closed(CloseReason::Unknown))
    );
    assert_eq!(
      balloon_outcome(balloon::HIDE),
      Some(Outcome::Closed(CloseReason::Unknown))
    );
    assert_eq!(balloon_outcome(0x0200), None);
  }

  #[test]
  fn responses_map_to_outcomes() {
    let (default, dismiss) = ("com.apple.default", "com.apple.dismiss");
    assert_eq!(
      response_outcome(default, default, dismiss),
      Outcome::Clicked
    );
    assert_eq!(
      response_outcome(dismiss, default, dismiss),
      Outcome::Closed(CloseReason::Dismissed)
    );
    assert_eq!(
      response_outcome("retry", default, dismiss),
      Outcome::Action("retry".into())
    );
  }

  #[test]
  fn outcomes_end_in_one_close() {
    assert!(matches!(
      outcome_events(Outcome::Clicked)[..],
      [
        NotificationEvent::Clicked,
        NotificationEvent::Closed(CloseReason::Dismissed)
      ]
    ));
    assert!(matches!(
      &outcome_events(Outcome::Action("a".into()))[..],
      [
        NotificationEvent::Action(a),
        NotificationEvent::Closed(CloseReason::Dismissed)
      ] if a == "a"
    ));
    assert!(matches!(
      outcome_events(Outcome::Shown)[..],
      [NotificationEvent::Shown]
    ));
    assert!(!is_terminal(&Outcome::Shown));
    assert!(is_terminal(&Outcome::Clicked));
  }

  #[test]
  fn identifiers_and_categories() {
    assert_eq!(request_identifier(7, None), "laufey.notif.7");
    assert_eq!(request_identifier(7, Some("")), "laufey.notif.7");
    assert_eq!(request_identifier(7, Some("build")), "build");
    let actions = [
      NotificationAction {
        id: "a".into(),
        title: "A".into(),
      },
      NotificationAction {
        id: "b".into(),
        title: "B".into(),
      },
    ];
    assert_eq!(category_key(&actions), "a\x1fA\x1eb\x1fB\x1e");
    assert_eq!(category_key(&[]), "");
  }

  #[test]
  fn registry_tracks_tags_and_ids() {
    let mut registry = Registry::<u32, &str>::default();
    registry.insert(1, 100, Some("build"), "one");
    assert_eq!(registry.tagged(Some("build")), Some(1));
    assert_eq!(registry.tagged(Some("")), None);
    assert_eq!(registry.tagged(None), None);
    assert_eq!(registry.key(&100), Some(1));

    registry.insert(2, 100, Some("build"), "two");
    assert_eq!(registry.remove(1), Some((100, "one")));
    assert_eq!(registry.key(&100), Some(2));
    assert_eq!(registry.tagged(Some("build")), Some(2));

    assert_eq!(registry.remove(2), Some((100, "two")));
    assert_eq!(registry.key(&100), None);
    assert_eq!(registry.tagged(Some("build")), None);
    assert_eq!(registry.remove(2), None);
  }
}
