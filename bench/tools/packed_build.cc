#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <darts.h>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>
using Clock = std::chrono::steady_clock;

uint32_t load32(const std::vector<char> &data, size_t &pos) {
  uint32_t val;
  if (pos > data.size() || data.size() - pos < 4)
    throw std::runtime_error("truncated");
  std::memcpy(&val, data.data() + pos, 4);
  pos += 4;
  return val;
}
int main(int argc, char **argv) {
  if (argc < 2)
    return 2;
  size_t rounds = argc > 2 ? std::stoul(argv[2]) : 7;
  std::ifstream f(argv[1], std::ios::binary | std::ios::ate);
  auto len = f.tellg();
  if (len < 0)
    return 3;
  std::vector<char> input(static_cast<size_t>(len));
  f.seekg(0);
  f.read(input.data(), len);
  if (!f)
    return 4;
  size_t pos = 0;
  auto n = load32(input, pos);
  std::vector<char> data;
  std::vector<size_t> starts, lengths;
  std::vector<int> values;
  data.reserve(input.size());
  starts.reserve(n);
  lengths.reserve(n);
  values.reserve(n);
  for (uint32_t i = 0; i < n; ++i) {
    auto len = load32(input, pos);
    auto v = load32(input, pos);
    if (len > input.size() - pos)
      return 5;
    starts.push_back(data.size());
    lengths.push_back(len);
    values.push_back(v);
    data.insert(data.end(), input.data() + pos, input.data() + pos + len);
    data.push_back(0);
    pos += len;
  }
  std::vector<const char *> keys;
  keys.reserve(n);
  for (auto start : starts)
    keys.push_back(data.data() + start);
  std::vector<double> times;
  size_t size = 0;
  for (size_t r = 0; r < rounds; ++r) {
    Darts::DoubleArray da;
    auto start = Clock::now();
    if (da.build(n, keys.data(), lengths.data(), values.data()))
      return 6;
    times.push_back(
        std::chrono::duration<double, std::milli>(Clock::now() - start)
            .count());
    size = da.total_size();
    for (size_t i = 0; i < n; ++i)
      if (da.exactMatchSearch<int>(keys[i], lengths[i]) != values[i])
        return 7;
  }
  std::sort(times.begin(), times.end());
  std::cout << "bytes=" << size << " build_ms=" << times[rounds / 2] << "\n";
}
