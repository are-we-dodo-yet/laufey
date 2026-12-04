#include <malloc.h>

#include <algorithm>
#include <climits>
#include <cstddef>

#if defined(__GLIBC__) && __GLIBC_PREREQ(2, 33)

static constexpr size_t kIntMax = INT_MAX;

static int Clamp(size_t value, size_t limit = kIntMax) {
  return static_cast<int>(std::min(value, limit));
}

extern "C" __attribute__((visibility("default"))) struct mallinfo
mallinfo() noexcept {
  struct mallinfo2 info = mallinfo2();
  struct mallinfo result = {};
  result.arena = Clamp(info.arena);
  result.hblkhd = Clamp(info.hblkhd, kIntMax - result.arena);
  result.ordblks = Clamp(info.ordblks);
  result.smblks = Clamp(info.smblks);
  result.hblks = Clamp(info.hblks);
  result.usmblks = Clamp(info.usmblks);
  result.fsmblks = Clamp(info.fsmblks);
  result.uordblks = Clamp(info.uordblks);
  result.fordblks = Clamp(info.fordblks);
  result.keepcost = Clamp(info.keepcost);
  return result;
}

#endif
