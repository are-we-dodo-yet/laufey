// Copyright 2026 Francesco Taddia. All rights reserved. MIT license.

// Sender URL of a WKScriptMessage, shared by the macOS and iOS backends.

#ifndef LAUFEY_WEBVIEW_WK_SENDER_URL_H_
#define LAUFEY_WEBVIEW_WK_SENDER_URL_H_

#import <WebKit/WebKit.h>

#include <string>

// A host as an origin compares it: lowercase, and an IPv6 literal without the
// brackets, which NSURL drops and WKSecurityOrigin may keep.
inline NSString* LaufeyOriginHost(NSString* host) {
  NSString* lower = host.lowercaseString ?: @"";
  if (lower.length >= 2 && [lower hasPrefix:@"["] && [lower hasSuffix:@"]"]) {
    return [lower substringWithRange:NSMakeRange(1, lower.length - 2)];
  }
  return lower;
}

// A port as an origin compares it: the scheme's default port and no port at
// all are the same.
inline NSInteger LaufeyOriginPort(NSString* scheme, NSInteger port) {
  if ((port == 80 && [scheme isEqualToString:@"http"]) ||
      (port == 443 && [scheme isEqualToString:@"https"])) {
    return 0;
  }
  return port;
}

// URL of the document that posted `message`, or "" when it cannot be trusted.
//
// frameInfo.request carries the document's URL, following pushState, but the
// sending web process computes it, and that process is the party being
// checked. frameInfo.securityOrigin is the UI process's own record of the
// frame's origin, which the page cannot influence but which carries no path.
// The URL is only reported when both agree, so a URL forged by a compromised
// web process is dropped. Documents with an opaque origin (data: URLs,
// loadHTMLString without a base URL) have no origin to agree with and are
// reported as unknown.
inline std::string LaufeySenderURL(WKScriptMessage* message) {
  WKFrameInfo* info = message.frameInfo;
  NSURL* url = info.request.URL;
  WKSecurityOrigin* origin = info.securityOrigin;
  const char* url_str = url.absoluteString.UTF8String;
  if (!url_str || !origin) {
    return "";
  }

  NSString* scheme = url.scheme.lowercaseString ?: @"";
  NSString* origin_scheme = origin.protocol.lowercaseString ?: @"";
  if (scheme.length == 0 || ![scheme isEqualToString:origin_scheme] ||
      ![LaufeyOriginHost(url.host)
          isEqualToString:LaufeyOriginHost(origin.host)] ||
      LaufeyOriginPort(scheme, url.port.integerValue) !=
          LaufeyOriginPort(scheme, origin.port)) {
    return "";
  }
  return url_str;
}

#endif  // LAUFEY_WEBVIEW_WK_SENDER_URL_H_
