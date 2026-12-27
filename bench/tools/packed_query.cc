#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <darts.h>
#include <fstream>
#include <iostream>
#include <numeric>
#include <stdexcept>
#include <string>
#include <vector>

using Clock = std::chrono::steady_clock;
struct Key {
  const char *data;
  size_t len;
  uint32_t value;
};
std::vector<char> read_all(const char *path) {
  std::ifstream f(path, std::ios::binary | std::ios::ate);
  const auto len = f.tellg();
  if (len < 0)
    throw std::runtime_error("read");
  std::vector<char> result(static_cast<size_t>(len));
  f.seekg(0);
  f.read(result.data(), len);
  if (!f)
    throw std::runtime_error("read");
  return result;
}
uint32_t load32(const std::vector<char> &data, size_t &pos) {
  uint32_t val;
  if (pos > data.size() || data.size() - pos < sizeof(val))
    throw std::runtime_error("truncated");
  std::memcpy(&val, data.data() + pos, sizeof(val));
  pos += sizeof(val);
  return val;
}
inline uint32_t offset(uint32_t unit) {
  return (unit >> 10) << ((unit & 512) >> 6);
}
// Equivalent checks to Yada's native safe exact lookup.
inline int checked_lookup(const uint32_t *units, size_t len, const Key &key) {
  if (len == 0 || key.len == 0 || (units[0] >> 31))
    return -1;
  size_t base = offset(units[0]);
  uint32_t unit = 0;
  for (size_t i = 0; i < key.len; ++i) {
    auto label = static_cast<uint8_t>(key.data[i]);
    auto index = base ^ label;
    if (index >= len)
      return -1;
    unit = units[index];
    if ((unit & 0x800000ff) != label || label == 0)
      return -1;
    base = index ^ offset(unit);
  }
  if (!(unit & 256) || base >= len)
    return -1;
  auto leaf = units[base];
  return leaf >> 31 ? static_cast<int>(leaf & 0x7fffffff) : -1;
}
int main(int argc, char **argv) {
  if (argc != 3)
    return 2;
  auto data = read_all(argv[1]);
  auto image = read_all(argv[2]);
  if (image.size() % 4)
    return 3;
  std::vector<uint32_t> units(image.size() / 4);
  std::memcpy(units.data(), image.data(), image.size());
  Darts::DoubleArray da;
  da.set_array(units.data(), units.size());
  size_t pos = 0;
  auto n = load32(data, pos);
  std::vector<Key> keys;
  keys.reserve(n);
  for (uint32_t i = 0; i < n; ++i) {
    auto len = load32(data, pos);
    auto value = load32(data, pos);
    if (len > data.size() - pos)
      return 4;
    keys.push_back({data.data() + pos, len, value});
    pos += len;
  }
  for (auto &k : keys) {
    if (da.exactMatchSearch<int>(k.data, k.len) != static_cast<int>(k.value) ||
        checked_lookup(units.data(), units.size(), k) !=
            static_cast<int>(k.value))
      return 5;
  }
  std::vector<size_t> order(n);
  std::iota(order.begin(), order.end(), 0);
  uint64_t seed = 0x123456789abcdefULL;
  for (size_t i = n - 1; i > 0; --i) {
    seed ^= seed << 13;
    seed ^= seed >> 7;
    seed ^= seed << 17;
    std::swap(order[i], order[seed % (i + 1)]);
  }
  std::vector<double> original, checked;
  uint64_t total = 0;
  for (int r = 0; r < 9; ++r) {
    for (int mode : {r % 2, 1 - r % 2}) {
      auto start = Clock::now();
      uint64_t check = 0;
      if (mode == 0) {
        for (auto i : order)
          check += da.exactMatchSearch<int>(keys[i].data, keys[i].len);
        original.push_back(
            std::chrono::duration<double, std::nano>(Clock::now() - start)
                .count() /
            n);
      } else {
        for (auto i : order)
          check += checked_lookup(units.data(), units.size(), keys[i]);
        checked.push_back(
            std::chrono::duration<double, std::nano>(Clock::now() - start)
                .count() /
            n);
      }
      total += check;
    }
  }
  std::sort(original.begin(), original.end());
  std::sort(checked.begin(), checked.end());
  std::cout << "unchecked_ns=" << original[4] << " checked_ns=" << checked[4]
            << " checksum=" << total << "\n";
}
