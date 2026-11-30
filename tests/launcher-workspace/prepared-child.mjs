// Compile shipping Win32 creation custody against a recording host facade (or emit a Windows probe).
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const output = resolve(process.argv[2]);
const shippingSource = process.env.AETHER_LAUNCHER_TREE
  ? join(process.env.AETHER_LAUNCHER_TREE, 'engine/src/windows/system/temporary_app_launch.cpp')
  : new URL('../../engine/src/windows/system/temporary_app_launch.cpp', import.meta.url);
const source = readFileSync(shippingSource, 'utf8');
const start = source.indexOf('struct Handle {');
const end = source.indexOf('struct ComApartment {', start);
assert.ok(start >= 0 && end > start, 'shipping creation fence must be included');
const fence = source.slice(start, end);
if (process.argv[3] === '--emit-native') {
  const fixture = readFileSync(new URL('./crash-native.cpp', import.meta.url), 'utf8');
  const include = '#include "shipping-fence.hpp"';
  assert.ok(fixture.includes(include));
  writeFileSync(join(output, 'aether-crash-native.generated.cpp'), fixture.replace(include, fence));
  process.exit(0);
}
const facade = String.raw`
#include <cassert>
#include <cstddef>
#include <cstdio>
#include <memory>
#include <string_view>
#include <utility>
using HANDLE = const void*;
using SIZE_T = std::size_t;
using LPPROC_THREAD_ATTRIBUTE_LIST = unsigned char*;
const auto INVALID_HANDLE_VALUE = reinterpret_cast<HANDLE>(-1);
constexpr int TRUE=1, FALSE=0, CREATE_SUSPENDED=4, EXTENDED_STARTUPINFO_PRESENT=8;
constexpr int STARTF_USESHOWWINDOW=16, SW_SHOWNORMAL=1, PROC_THREAD_ATTRIBUTE_JOB_LIST=32;
constexpr int JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE=64, JobObjectExtendedLimitInformation=1;
struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION { struct { int LimitFlags; } BasicLimitInformation; };
struct PROCESS_INFORMATION { HANDLE hProcess; HANDLE hThread; };
struct STARTUPINFOEXW {
    struct Basic { SIZE_T cb; int dwFlags, wShowWindow; } StartupInfo;
    LPPROC_THREAD_ATTRIBUTE_LIST lpAttributeList;
};
int j, e, p, t;
const HANDLE job = &j, event = &e, process = &p, thread = &t;
struct { bool armed, attributed, settled, failArm, failAttribute, failCreate, failJobClose;
         int creates, closes, deleted, jobCloses, signals, jobClosesAtFirstSignal; } calls;
HANDLE CreateJobObjectW(void* a, void* b) { assert(!a && !b); return job; }
HANDLE CreateEventW(void* a, bool manual, bool signaled, void* b) {
    assert(!a && !b && manual && !signaled); return event;
}
bool SetInformationJobObject(HANDLE h, int c, JOBOBJECT_EXTENDED_LIMIT_INFORMATION* info, SIZE_T size) {
    assert(h == job && c == JobObjectExtendedLimitInformation && size == sizeof(*info));
    assert(info->BasicLimitInformation.LimitFlags == JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE);
    return calls.armed = !calls.failArm;
}
bool InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST list, int n, int, SIZE_T* size) {
    assert(n == 1); if (!list) { *size = 32; return false; } return true;
}
bool UpdateProcThreadAttribute(LPPROC_THREAD_ATTRIBUTE_LIST list, int, int type, HANDLE* handle, SIZE_T size, void*, void*) {
    assert(list && type == PROC_THREAD_ATTRIBUTE_JOB_LIST && size == sizeof(HANDLE) && *handle == job);
    return calls.attributed = !calls.failAttribute;
}
void DeleteProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST list) { assert(list); ++calls.deleted; }
bool CreateProcessW(const wchar_t*, wchar_t*, void*, void*, bool inherit, int flags, void*, const wchar_t*,
                    STARTUPINFOEXW::Basic* info, PROCESS_INFORMATION* out) {
    assert(calls.armed && calls.attributed && !calls.settled && !inherit);
    assert(flags == (CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT));
    assert(info->cb == sizeof(STARTUPINFOEXW) && reinterpret_cast<STARTUPINFOEXW*>(info)->lpAttributeList);
    ++calls.creates;
    if (calls.failCreate) return false;
    *out = {process, thread}; return true;
}
bool CloseHandle(HANDLE h) {
    assert(h == job || h == event || h == process || h == thread);
    if (h == job && calls.failJobClose) return false;
    ++calls.closes;
    if (h == job) ++calls.jobCloses;
    return true;
}
bool SetEvent(HANDLE h) {
    assert(h == event);
    if (++calls.signals == 1) calls.jobClosesAtFirstSignal = calls.jobCloses;
    return calls.settled = true;
}
`;
const behavior = String.raw`
int main(int argc, char** argv) {
    PROCESS_INFORMATION pi{};
    wchar_t argv0[] = L"probe";
    // Sample at the signal itself: a live peer can stop there, so a later close cannot count.
    if (argc == 2) {
        const auto mode = std::string_view(argv[1]);
        if (mode == "pre-create") {
            { CreationFence f; assert(f.arm()); }
            assert(!calls.creates && calls.signals == 1 && calls.jobClosesAtFirstSignal == 1
                   && "pre-create receipt preceded shell job close");
            std::puts("PRE-CREATE CLOSE: armed shell reference retired before completion signal");
        } else if (mode == "close-refusal") {
            {
                CreationFence f; assert(f.arm());
                calls.failJobClose = true;
                assert(f.create(L"probe", argv0, L".", pi));
                PreparedChild child{pi};
                assert(!calls.settled && !calls.jobCloses && "a refused close must not publish completion");
                calls.failJobClose = false;
            }
            assert(calls.signals == 1 && calls.jobClosesAtFirstSignal == 1);
            std::puts("CLOSE REFUSAL: no receipt until successful shell job close");
        } else {
            assert(mode == "after-create");
            {
                CreationFence f; assert(f.arm()); assert(f.create(L"probe", argv0, L".", pi));
                PreparedChild child{pi};
                assert(calls.creates == 1 && calls.signals == 1 && calls.jobClosesAtFirstSignal == 1
                       && child.process.value == process && child.thread.value == thread
                       && "created-child receipt preceded shell job close");
            }
            assert(calls.signals == 1 && calls.jobCloses == 1);
            std::puts("CREATED CLOSE: armed shell reference retired before completion signal");
        }
        return 0;
    }
    calls.failArm = true;
    { CreationFence f; assert(!f.arm()); }
    assert(!calls.creates && calls.settled && calls.closes == 2);
    std::puts("UNAVAILABLE: arm failure creates nothing and settles the fence");
    calls = {}; calls.failAttribute = true;
    { CreationFence f; assert(f.arm()); assert(!f.create(L"probe", argv0, L".", pi)); }
    assert(!calls.creates && calls.settled && calls.deleted == 1);
    std::puts("ATTRIBUTE REFUSAL: no unguarded CreateProcess fallback");
    calls = {}; calls.failCreate = true;
    { CreationFence f; assert(f.arm()); assert(!f.create(L"probe", argv0, L".", pi)); assert(calls.settled); }
    assert(calls.creates == 1 && calls.deleted == 1);
    std::puts("CREATE FAILURE: native call settles before return and removes attributes");
    calls = {};
    { CreationFence f; assert(f.arm()); assert(f.create(L"probe", argv0, L".", pi));
      PreparedChild child{pi}; assert(calls.settled && child.process.value == process && child.thread.value == thread);
      f.job.close(); assert(calls.closes == 1); }
    assert(calls.creates == 1 && calls.deleted == 1 && calls.closes == 4);
    std::puts("PREPARED: atomic job list, non-inherited and exact child handles");
}
`;
const run = mkdtempSync(join(output, 'aether-prepared-'));
const file = join(run, 'probe.cpp');
const binary = join(run, 'probe');
writeFileSync(file, facade + fence + behavior);
execFileSync(process.env.CXX || 'clang++', ['-std=c++20', '-Wall', '-Wextra', '-Werror', file, '-o', binary], { stdio: 'inherit' });
execFileSync(binary, [], { stdio: 'inherit' });
let refused = false;
for (const phase of ['pre-create', 'after-create', 'close-refusal']) {
  try { execFileSync(binary, [phase], { stdio: 'inherit' }); } catch { refused = true; }
}
if (refused) process.exitCode = 1;