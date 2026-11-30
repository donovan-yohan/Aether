// Built by prepared-child.mjs --emit-native. Headless fixtures only; no installed binaries.
#include <windows.h>
#include <cstdio>
#include <filesystem>
#include <memory>
#include <stdexcept>
#include <string>
#include <utility>

bool stopAtFence = false;
bool stopAfterSignal = false;
PROCESS_INFORMATION suspended{};
BOOL createForFixture(LPCWSTR app, LPWSTR args, LPSECURITY_ATTRIBUTES ps, LPSECURITY_ATTRIBUTES ts,
                      BOOL inherit, DWORD flags, LPVOID env, LPCWSTR cwd, LPSTARTUPINFOW startup,
                      LPPROCESS_INFORMATION pi) {
    const auto created = CreateProcessW(app, args, ps, ts, inherit, flags, env, cwd, startup, pi);
    if (created && stopAtFence) {
        // Hold after the OS creates the suspended child but before shipping code sees the return.
        std::printf("%p %p\n", pi->hProcess, pi->hThread); std::fflush(stdout);
        Sleep(INFINITE);
    }
    if (created && stopAfterSignal) suspended = *pi;
    return created;
}

BOOL signalForFixture(HANDLE event) {
    const auto signaled = SetEvent(event);
    if (signaled && stopAfterSignal && suspended.hProcess) {
        // This witness is inside the shipping SetEvent call, before its next instruction.
        std::printf("%p %p\n", suspended.hProcess, suspended.hThread); std::fflush(stdout);
        Sleep(INFINITE);
    }
    return signaled;
}
#define CreateProcessW createForFixture
#define SetEvent signalForFixture
#include "shipping-fence.hpp"
#undef CreateProcessW
#undef SetEvent

namespace fs = std::filesystem;
constexpr DWORD budget = 5000;
void require(bool ok, const char* message) { if (!ok) throw std::runtime_error(message); }

struct Reap {
    HANDLE process;
    ~Reap() {
        if (WaitForSingleObject(process, 0) == WAIT_TIMEOUT) {
            TerminateProcess(process, 89);
            WaitForSingleObject(process, budget);
        }
    }
};

std::wstring command(const fs::path& path, const wchar_t* arg = L"") {
    return L"\"" + path.wstring() + L"\" " + arg;
}

void transfer(HANDLE writer, char c) {
    DWORD n = 0;
    require(WriteFile(writer, &c, 1, &n, nullptr) && n == 1, "fixture release write");
}

std::string line(HANDLE reader) {
    std::string result;
    const auto stop = GetTickCount64() + budget;
    while (GetTickCount64() < stop && result.size() < 128) {
        DWORD available = 0, n = 0;
        require(PeekNamedPipe(reader, nullptr, 0, nullptr, &available, nullptr) != FALSE, "fixture receipt pipe");
        if (!available) { Sleep(1); continue; }
        char c = 0;
        require(ReadFile(reader, &c, 1, &n, nullptr) && n == 1, "fixture receipt read");
        if (c == '\n') return result;
        result += c;
    }
    throw std::runtime_error("fixture receipt deadline");
}

void pair(HANDLE reader, void*& a, void*& b) {
    require(sscanf_s(line(reader).c_str(), "%p %p", &a, &b) == 2 && a && b, "two exact fixture handles");
}

Handle duplicate(HANDLE peer, HANDLE value) {
    HANDLE dup = nullptr;
    require(DuplicateHandle(peer, value, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS) != FALSE,
            "fixture handle duplication");
    return Handle(dup);
}

void crash(HANDLE process) {
    require(TerminateProcess(process, 42) != FALSE && WaitForSingleObject(process, budget) == WAIT_OBJECT_0,
            "abrupt shell first, then actual kernel process signal");
}

int shell(bool fenced, bool signaled = false) {
    // Explicit handles and barriers (no cleanup unwinding when the test terminates this process).
    CreationFence fence;
    require(fence.arm(), "arm shipping job");
    std::printf("%p %p\n", fence.job.value, fence.done.value); std::fflush(stdout);
    require(std::getchar() == 'c', "independent owner acknowledged before shipping create");
    stopAtFence = fenced;
    stopAfterSignal = signaled;
    const auto image = fs::absolute(L"AetherCustodyProbe.exe");
    auto argv0 = command(image);
    PROCESS_INFORMATION pi{};
    require(fence.create(image.c_str(), argv0.data(), nullptr, pi), "shipping suspended create");
    PreparedChild child(pi);
    std::printf("%p %p\n", child.process.value, child.thread.value); std::fflush(stdout);
    Sleep(INFINITE);
    return 90;
}

void scenario(const fs::path& exe, const fs::path& dir, std::wstring mode) {
    require(fs::create_directory(dir), "use a fresh owned scenario directory");
    fs::copy_file(exe.parent_path() / L"aether-crash-probe-gui.exe", dir / L"AetherCustodyProbe.exe");
    SECURITY_ATTRIBUTES sa{sizeof(sa), nullptr, TRUE};
    HANDLE input = nullptr, writer = nullptr, reader = nullptr, output = nullptr;
    require(CreatePipe(&input, &writer, &sa, 0) != FALSE, "shell input pipe");
    Handle shellInput(input), signal(writer);
    require(CreatePipe(&reader, &output, &sa, 0) != FALSE, "shell receipt pipe");
    Handle receipt(reader), shellOutput(output);
    require(SetHandleInformation(writer, HANDLE_FLAG_INHERIT, 0) && SetHandleInformation(reader, HANDLE_FLAG_INHERIT, 0),
            "controller pipe ends never inherited");
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup); startup.dwFlags = STARTF_USESTDHANDLES;
    startup.hStdInput = input; startup.hStdOutput = output; startup.hStdError = output;
    PROCESS_INFORMATION pi{};
    auto cmd = command(exe, mode == L"--fence" ? L"--shell-fence"
                          : mode == L"--cancel-live" ? L"--shell-cancel-live" : L"--shell");
    require(CreateProcessW(exe.c_str(), cmd.data(), nullptr, nullptr, TRUE, CREATE_NO_WINDOW, nullptr, dir.c_str(),
                           &startup, &pi) != FALSE, "emulator creation");
    Handle peer(pi.hProcess), bootstrap(pi.hThread);
    Reap reapShell{peer.value};
    shellInput.close(); shellOutput.close();
    void* jobRaw = nullptr; void* doneRaw = nullptr;
    pair(reader, jobRaw, doneRaw);
    auto job = duplicate(peer.value, jobRaw);
    auto done = duplicate(peer.value, doneRaw);
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION accounting{};
    require(WaitForSingleObject(done.value, 0) == WAIT_TIMEOUT, "no premature creation fence");
    require(QueryInformationJobObject(job.value, JobObjectBasicAccountingInformation, &accounting, sizeof(accounting), nullptr)
            && accounting.TotalProcesses == 0, "job starts empty");
    if (mode == L"--early") {
        crash(peer.value);
        require(QueryInformationJobObject(job.value, JobObjectBasicAccountingInformation, &accounting, sizeof(accounting), nullptr)
                && accounting.TotalProcesses == 0 && !fs::exists(dir / L"entered"), "pre-ACK death never creates a child");
        std::puts("EARLY: shell stopped before create permission; zero job members");
        return;
    }
    transfer(writer, 'c');
    void* appRaw = nullptr; void* threadRaw = nullptr;
    pair(reader, appRaw, threadRaw);
    auto app = duplicate(peer.value, appRaw);
    auto thread = duplicate(peer.value, threadRaw);
    Reap reapProbe{app.value};
    BOOL member = FALSE;
    require(WaitForSingleObject(done.value, 0) == (mode == L"--fence" ? WAIT_TIMEOUT : WAIT_OBJECT_0)
            && IsProcessInJob(app.value, job.value, &member) && member
            && GetProcessIdOfThread(thread.value) == GetProcessId(app.value) && !fs::exists(dir / L"entered"),
            "exact app/thread are suspended members before final release");
    if (mode == L"--cancel-live") {
        require(WaitForSingleObject(peer.value, 0) == WAIT_TIMEOUT
                && WaitForSingleObject(app.value, 0) == WAIT_TIMEOUT, "both exact processes start held and live");
        job.close(); // cancel without asking the shell to run any more code
        require(WaitForSingleObject(app.value, budget) == WAIT_OBJECT_0 && !fs::exists(dir / L"entered"),
                "cancel after receipt kills only the never-released child, even with shell stalled");
        require(WaitForSingleObject(peer.value, 0) == WAIT_TIMEOUT, "shell is still alive after exact child exit");
        std::puts("CANCEL LIVE: exact child exited without entry while shell is held inside completion signal");
        return;
    }
    if (mode == L"--crash" || mode == L"--fence") {
        crash(peer.value);
        if (mode == L"--fence") {
            HANDLE witnesses[] = {done.value, peer.value};
            require(WaitForMultipleObjects(2, witnesses, FALSE, budget) == WAIT_OBJECT_0 + 1,
                    "kernel shell exit settles the still-unsignaled fence");
        }
        require(WaitForSingleObject(app.value, 0) == WAIT_TIMEOUT, "independent job owner still holds exact child");
        job.close();
        require(WaitForSingleObject(app.value, budget) == WAIT_OBJECT_0 && !fs::exists(dir / L"entered"),
                "armed last close retires this exact unresumed process");
        std::puts(mode == L"--fence" ? "FENCE: no completion signal; exact app retired after kernel shell exit"
                                     : "CRASH: exact suspended app exited without executing after independent job close");
        return;
    }
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
    require(SetInformationJobObject(job.value, JobObjectExtendedLimitInformation, &limits, sizeof(limits)) != FALSE,
            "custodian disarms before resume");
    crash(peer.value); // killed inside the gap formerly owned by the dying shell
    require(ResumeThread(thread.value) == 1, "live custodian completes the accepted release after shell death");
    job.close();
    const auto stop = GetTickCount64() + budget;
    while (!fs::exists(dir / L"entered") && GetTickCount64() < stop) Sleep(1);
    require(fs::exists(dir / L"entered") && WaitForSingleObject(app.value, 0) == WAIT_TIMEOUT,
            "probe executed and remains live after shell and job closed");
    std::puts("POSITIVE: released app executes and survives abrupt shell stop and last job close");
}

int wmain(int argc, wchar_t** argv) {
    try {
        const auto exe = fs::absolute(argv[0]);
        if (exe.filename() == L"AetherCustodyProbe.exe") {
            Handle file(CreateFileW(L"entered", GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr));
            require(file.value != INVALID_HANDLE_VALUE, "exact fixture entry marker");
            file.close();
            Sleep(INFINITE);
            return 91;
        }
        if (argc == 2 && std::wstring(argv[1]) == L"--shell") return shell(false);
        if (argc == 2 && std::wstring(argv[1]) == L"--shell-fence") return shell(true);
        if (argc == 2 && std::wstring(argv[1]) == L"--shell-cancel-live") return shell(false, true);
        require(argc == 3, "usage: aether-crash-native.exe (--early|--fence|--crash|--cancel-live|--positive) <fresh-case-dir>");
        const std::wstring mode = argv[1];
        require(mode == L"--early" || mode == L"--fence" || mode == L"--crash"
                || mode == L"--cancel-live" || mode == L"--positive", "invalid mode");
        BOOL inJob = FALSE;
        require(IsProcessInJob(GetCurrentProcess(), nullptr, &inJob) && !inJob, "run isolated from ambient jobs");
        scenario(exe, fs::absolute(argv[2]), mode);
        return 0;
    } catch (const std::exception& e) {
        std::fprintf(stderr, "%s\n", e.what());
        return 2;
    }
}