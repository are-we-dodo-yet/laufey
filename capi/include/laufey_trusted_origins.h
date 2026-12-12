// Copyright 2026 Francesco Taddia. All rights reserved. MIT license.
// Per-window trusted origins, as set by the runtime through
// `set_trusted_origins`. Backends use them to install the JS bridge only in
// documents from those origins. Origins arrive normalized by the runtime
// (`scheme://host[:port]`); this header only stores and compares them.

#ifndef LAUFEY_TRUSTED_ORIGINS_H_
#define LAUFEY_TRUSTED_ORIGINS_H_

#include <cstddef>
#include <cstdint>
#include <map>
#include <mutex>
#include <string>
#include <vector>

// Default-constructed, a policy trusts nothing.
struct LaufeyTrustPolicy {
  bool any_origin = false;
  std::vector<std::string> origins;

  // From the `set_trusted_origins` arguments; the entry "*" trusts any origin.
  static LaufeyTrustPolicy FromC(const char* const* entries, size_t count) {
    LaufeyTrustPolicy policy;
    for (size_t i = 0; entries && i < count; ++i) {
      if (!entries[i] || !*entries[i])
        continue;
      std::string entry = entries[i];
      if (entry == "*") {
        policy.any_origin = true;
      } else {
        policy.origins.push_back(std::move(entry));
      }
    }
    return policy;
  }

  // `origin` is the document's serialized origin; "null" (opaque) never
  // matches.
  bool Allows(const std::string& origin) const {
    if (origin.empty() || origin == "null")
      return false;
    if (any_origin)
      return true;
    for (const auto& trusted : origins) {
      if (trusted == origin)
        return true;
    }
    return false;
  }

  // As a JS expression for init scripts: `"*"` or an array of strings.
  // Quotes, backslashes and control characters are dropped or escaped so the
  // script stays well formed whatever the runtime passes.
  std::string ToJs() const {
    if (any_origin)
      return "\"*\"";
    std::string out = "[";
    for (size_t i = 0; i < origins.size(); ++i) {
      out += i > 0 ? ",\"" : "\"";
      for (char c : origins[i]) {
        if (c == '"' || c == '\\')
          out += '\\';
        if (static_cast<unsigned char>(c) >= 0x20)
          out += c;
      }
      out += "\"";
    }
    return out + "]";
  }
};

// Policies of every window, keyed by laufey window id. Thread-safe.
class LaufeyTrustedOrigins {
 public:
  void Set(uint32_t window_id, LaufeyTrustPolicy policy) {
    std::lock_guard<std::mutex> lock(mutex_);
    policies_[window_id] = std::move(policy);
  }

  LaufeyTrustPolicy Get(uint32_t window_id) const {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = policies_.find(window_id);
    return it == policies_.end() ? LaufeyTrustPolicy() : it->second;
  }

  void Remove(uint32_t window_id) {
    std::lock_guard<std::mutex> lock(mutex_);
    policies_.erase(window_id);
  }

 private:
  mutable std::mutex mutex_;
  std::map<uint32_t, LaufeyTrustPolicy> policies_;
};

#endif  // LAUFEY_TRUSTED_ORIGINS_H_
