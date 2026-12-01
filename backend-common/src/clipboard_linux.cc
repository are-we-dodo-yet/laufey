// Copyright 2025 Divy Srivastava. All rights reserved. MIT license.
//
// GTK3 clipboard (the CLIPBOARD selection). Both backends (CEF, webview)
// already link and initialize GTK on Linux, so we use the in-process
// clipboard rather than shelling out to xclip / wl-clipboard.

#include <gtk/gtk.h>

#include "laufey_backend_common.h"

#include <cstdlib>
#include <cstring>
#include <string>

namespace laufey_common {

namespace {

struct PendingClipboardRead {
  laufey_clipboard_text_fn cb;
  void* user_data;
};

void OnClipboardText(GtkClipboard*, const gchar* text, gpointer data) {
  auto* read = static_cast<PendingClipboardRead*>(data);
  read->cb(read->user_data, text);
  delete read;
}

}  // namespace

void ClipboardReadTextLinux(laufey_clipboard_text_fn cb, void* user_data) {
  GtkClipboard* clipboard = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
  if (!clipboard) {
    cb(user_data, nullptr);
    return;
  }
  gtk_clipboard_request_text(clipboard, OnClipboardText,
                             new PendingClipboardRead{cb, user_data});
}

void ClipboardWriteTextLinux(const std::string& text) {
  GtkClipboard* clipboard = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
  if (!clipboard)
    return;
  gtk_clipboard_set_text(clipboard, text.c_str(),
                         static_cast<gint>(text.size()));
  // Persist the contents so they survive this process exiting, if a clipboard
  // manager is running to take ownership.
  gtk_clipboard_store(clipboard);
}

}  // namespace laufey_common
