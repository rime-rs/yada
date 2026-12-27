// Compare the original Darts-clone builder and validate Rust-generated images.
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <darts.h>
#include <fstream>
#include <iostream>
#include <numeric>
#include <string>
#include <vector>
using Clock = std::chrono::steady_clock;
uint32_t read32(std::istream &in) {
  uint32_t v;
  in.read(reinterpret_cast<char *>(&v), 4);
  if (!in)
    throw std::runtime_error("read");
  return v;
}
int main(int argc, char **argv) {
  if (argc < 4)
    return 2;
  std::string mode = argv[1];
  std::ifstream f(argv[2], std::ios::binary);
  auto n = read32(f);
  std::vector<std::string> keys;
  std::vector<int> values;
  keys.reserve(n);
  values.reserve(n);
  for (uint32_t i = 0; i < n; ++i) {
    auto len = read32(f);
    auto value = read32(f);
    std::string k(len, '\0');
    f.read(k.data(), len);
    if (!f)
      return 3;
    keys.push_back(std::move(k));
    values.push_back(value);
  }
  std::vector<const char *> ptr;
  ptr.reserve(n);
  for (auto &k : keys)
    ptr.push_back(k.c_str());
  Darts::DoubleArray da;
  std::vector<uint32_t> image;
  auto t = Clock::now();
  if (mode == "build") {
    if (da.build(n, ptr.data(), nullptr, values.data()) != 0)
      return 4;
  } else {
    std::ifstream in(argv[3], std::ios::binary | std::ios::ate);
    auto bytes = in.tellg();
    if (bytes < 0 || bytes % 4)
      return 5;
    image.resize(static_cast<size_t>(bytes) / 4);
    in.seekg(0);
    in.read(reinterpret_cast<char *>(image.data()), bytes);
    da.set_array(image.data(), image.size());
  }
  auto build =
      std::chrono::duration<double, std::milli>(Clock::now() - t).count();
  if (mode == "build") {
    std::ofstream o(argv[3], std::ios::binary);
    o.write(static_cast<const char *>(da.array()), da.total_size());
  }
  for (uint32_t i = 0; i < n; ++i) {
    if (da.exactMatchSearch<int>(keys[i].data(), keys[i].size()) != values[i]) {
      std::cerr << "mismatch " << i << "\n";
      return 6;
    }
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
  std::vector<double> ns;
  uint64_t check = 0;
  for (int r = 0; r < 7; ++r) {
    auto q = Clock::now();
    for (auto i : order)
      check += da.exactMatchSearch<int>(keys[i].data(), keys[i].size());
    ns.push_back(
        std::chrono::duration<double, std::nano>(Clock::now() - q).count() / n);
  }
  std::sort(ns.begin(), ns.end());
  std::cout << "mode=" << mode << " keys=" << n << " bytes=" << da.total_size()
            << " build_ms=" << build << " query_ns=" << ns[3]
            << " checksum=" << check << "\n";
}
