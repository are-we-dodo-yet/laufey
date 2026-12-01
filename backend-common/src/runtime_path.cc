// Copyright 2025 Divy Srivastava. All rights reserved. MIT license.

#include "laufey_backend_common.h"

#include <cctype>
#include <string>
#include <vector>

namespace laufey_common {

std::string ColocatedRuntimePath(const std::string& exe_path) {
#if defined(_WIN32)
  std::string base = exe_path;
  size_t slash = base.find_last_of("/\\");
  size_t name_start = slash == std::string::npos ? 0 : slash + 1;
  if (base.size() - name_start > 4) {
    std::string ext = base.substr(base.size() - 4);
    for (char& c : ext) {
      c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    if (ext == ".exe") {
      base.resize(base.size() - 4);
    }
  }
  return base + ".dll";
#elif defined(__APPLE__)
  return exe_path + ".dylib";
#else
  return exe_path + ".so";
#endif
}

std::vector<std::string> UnwrappedExecutablePaths(const std::string& exe_path) {
  size_t slash = exe_path.find_last_of("/\\");
  size_t name_start = slash == std::string::npos ? 0 : slash + 1;
  std::string dir = exe_path.substr(0, name_start);
  std::string name = exe_path.substr(name_start);
  const std::string suffix = "-wrapped";
  std::vector<std::string> paths{exe_path};
  while (name.size() > 1 && name[0] == '.') {
    std::string rest = name.substr(1);
    size_t last = rest.find_last_not_of('_');
    if (last == std::string::npos)
      break;
    rest.resize(last + 1);
    if (rest.size() <= suffix.size() ||
        rest.compare(rest.size() - suffix.size(), suffix.size(), suffix) != 0)
      break;
    name = rest.substr(0, rest.size() - suffix.size());
    paths.push_back(dir + name);
  }
  return paths;
}

}  // namespace laufey_common
