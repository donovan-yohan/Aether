#!/usr/bin/env python3
"""Compile production lock classification/worker with registry and WinRT boundary fakes."""
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / 'engine/src/windows/system/wallpaper.cpp'


def extract(source, pattern):
    start = re.search(pattern, source, re.M).start()
    return source[start:source.index('\n}', start) + 2]


baseline = os.environ.get('AETHER_BACKGROUND_LOCK_BASELINE')
source = subprocess.check_output(['git', 'show', f'{baseline}:{SOURCE.relative_to(ROOT)}'], cwd=ROOT, text=True) if baseline else SOURCE.read_text()
# Include the legacy reader in predecessor runs, otherwise the specialized reader.
registry = (extract(source, r'^bool readDword\(') if baseline else
            extract(source, r'^enum class LockFlag') + ';\n' + extract(source, r'^LockFlag readLockFlag\('))

probe = r'''
#include <atomic>
#include <cstdlib>
#include <cwchar>
#include <iostream>
#include <string>
#include <utility>
using DWORD = unsigned int;
using BYTE = unsigned char;
using HKEY = const wchar_t*;
constexpr HKEY HKEY_CURRENT_USER = L"HKCU";
constexpr long ERROR_SUCCESS = 0, ERROR_FILE_NOT_FOUND = 2, ERROR_PATH_NOT_FOUND = 3,
    ERROR_ACCESS_DENIED = 5, ERROR_MORE_DATA = 234, ERROR_UNSUPPORTED_TYPE = 1630;
constexpr DWORD REG_DWORD = 4, REG_SZ = 1, KEY_READ = 1, RRF_RT_REG_DWORD = 16;
constexpr const wchar_t* kContentDeliveryKey = L"content";
constexpr const wchar_t* kLockScreenKey = L"lock";
struct Reading { long result = ERROR_SUCCESS; DWORD value = 0; DWORD type = REG_DWORD; DWORD size = 4; };
Reading rotating, slideshow;
Reading& reading(HKEY key, const wchar_t* name) {
    if (key == kContentDeliveryKey && std::wcscmp(name, L"RotatingLockScreenEnabled") == 0) return rotating;
    if (key == kLockScreenKey && std::wcscmp(name, L"SlideshowEnabled") == 0) return slideshow;
    std::abort();
}
long RegOpenKeyExW(HKEY, const wchar_t* key, DWORD, DWORD, HKEY* out) { *out = key; return ERROR_SUCCESS; }
long RegCloseKey(HKEY) { return ERROR_SUCCESS; }
long RegQueryValueExW(HKEY key, const wchar_t* name, void*, DWORD* type, BYTE* out, DWORD* size) {
    auto r = reading(key, name);
    *type = r.type; *size = r.size; *reinterpret_cast<DWORD*>(out) = r.value;
    return r.result;
}
long RegGetValueW(HKEY, const wchar_t* key, const wchar_t* name, DWORD flags, void*, void* out, DWORD* size) {
    if (flags != RRF_RT_REG_DWORD) std::abort();
    auto r = reading(key, name);
    if (r.result != ERROR_SUCCESS) return r.result;
    if (r.type != REG_DWORD) return ERROR_UNSUPPORTED_TYPE;
    *size = r.size; *static_cast<DWORD*>(out) = r.value;
    return ERROR_SUCCESS;
}
struct QString : std::wstring {
    using std::wstring::wstring;
    static QString fromWCharArray(const wchar_t* input) { return QString(input); }
    std::wstring toStdWString() const { return *this; }
    bool isEmpty() const { return empty(); }
};
#define QStringLiteral(s) QString(L##s)
#define qCWarning(category) std::wcerr
struct Wallpaper { static QString lockScreenMode(); };
std::atomic<bool> gShuttingDown = false;
int opens = 0, writes = 0;
void (*duringOpen)() = nullptr;
int caches = 0;
bool cacheReadable = true;
void (*duringCache)() = nullptr;
QString cacheWindowsStill(const QString& path) {
    ++caches;
    if (duringCache) duringCache();
    return cacheReadable ? path : QString{};
}
namespace winrt {
using hstring = std::wstring;
struct hresult_error { std::wstring message() const { return L"refused"; } };
enum class apartment_type { multi_threaded };
void init_apartment(apartment_type) {}
void uninit_apartment() {}
struct Async { int get() { return 0; } };
namespace Windows::Storage {
struct StorageFile {
    static Async GetFileFromPathAsync(const hstring&) { ++opens; if (duringOpen) duringOpen(); return {}; }
};
}
namespace Windows::System::UserProfile {
struct LockScreen {
    static Async SetImageFileAsync(int) { ++writes; return {}; }
};
}
}
'''

cases = r'''
int failures = 0;
void check(bool ok, const char* name) {
    std::cout << (ok ? "PASS " : "FAIL ") << name << '\n';
    if (!ok) ++failures;
}
int main() {
    check(Wallpaper::lockScreenMode() == L"picture", "explicit DWORD 0/0 is Picture");
    rotating = {ERROR_SUCCESS, 1};
    check(Wallpaper::lockScreenMode() == L"spotlight", "DWORD 1/0 is Spotlight");
    rotating = {}; slideshow = {ERROR_SUCCESS, 1};
    check(Wallpaper::lockScreenMode() == L"slideshow", "DWORD 0/1 is Slideshow");
    rotating = {ERROR_SUCCESS, 1};
    check(Wallpaper::lockScreenMode() == L"unknown", "conflicting active modes are not Picture");
    rotating = {}; slideshow = {ERROR_SUCCESS, 2};
    check(Wallpaper::lockScreenMode() == L"unknown", "unexpected DWORD is not a recognized mode");
    slideshow = {ERROR_FILE_NOT_FOUND};
    check(Wallpaper::lockScreenMode() == L"unknown", "missing slideshow is not explicit zero");
    rotating = {ERROR_PATH_NOT_FOUND}; slideshow = {};
    check(Wallpaper::lockScreenMode() == L"unknown", "missing registry path is not explicit zero");
    rotating = {ERROR_ACCESS_DENIED};
    check(Wallpaper::lockScreenMode() == L"unknown", "access denial is not explicit zero");
    rotating = {ERROR_SUCCESS, 0, REG_SZ};
    check(Wallpaper::lockScreenMode() == L"unknown", "wrong type is not explicit zero");
    rotating = {ERROR_SUCCESS, 0, REG_DWORD, 2};
    check(Wallpaper::lockScreenMode() == L"unknown", "bad DWORD size is not explicit zero");
    rotating = {};
    check(setLockScreenImageWorker(QString(L"fixture.jpg")).ok && opens == 1 && writes == 1,
          "confirmed Picture reaches the setter once");
    duringOpen = [] { rotating = {ERROR_SUCCESS, 1}; };
    check(!setLockScreenImageWorker(QString(L"fixture.jpg")).ok && opens == 2 && writes == 1,
          "mode changed during StorageFile open refuses the setter");
    check(!setLockScreenImageWorker(QString(L"fixture.jpg")).ok && writes == 1,
          "already unsupported mode cannot reach setter through direct worker");
#ifdef TEST_SYNC
    rotating = {}; duringOpen = nullptr;
    check(applyWindowsLockStill(QString(L"fixture.jpg")).isEmpty() && caches == 1 && opens == 3 && writes == 2,
          "Picture sync caches and sets its still");
    duringCache = [] { slideshow = {ERROR_SUCCESS, 1}; };
    check(!applyWindowsLockStill(QString(L"fixture.jpg")).isEmpty() && caches == 2 && opens == 3 && writes == 2,
          "mode changed during caching refuses the setter");
    check(!applyWindowsLockStill(QString(L"fixture.jpg")).isEmpty() && caches == 2 && writes == 2,
          "known Slideshow refuses before caching");
    slideshow = {}; duringCache = nullptr; cacheReadable = false;
    check(!applyWindowsLockStill(QString(L"fixture.jpg")).isEmpty() && caches == 3 && writes == 2,
          "unreadable cache refuses even in Picture");
#endif
    return failures == 0 ? 0 : 1;
}
'''

with tempfile.TemporaryDirectory(prefix='background-lock-', dir=os.environ.get('TMPDIR')) as temp:
    path = Path(temp) / 'lock.cpp'
    sync = [] if baseline else ['#define TEST_SYNC', extract(source, r'^QString applyWindowsLockStill\(')]
    path.write_text('\n'.join([probe, registry,
        extract(source, r'^QString Wallpaper::lockScreenMode\('),
        extract(source, r'^struct LockScreenResult') + ';',
        extract(source, r'^LockScreenResult setLockScreenImageWorker\('), *sync, cases]))
    output = str(path.with_suffix(''))
    subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++20', str(path), '-o', output], check=True)
    raise SystemExit(subprocess.run([output]).returncode)
