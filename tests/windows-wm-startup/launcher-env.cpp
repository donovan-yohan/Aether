// Build as a Windows console test with C++17 and the launcher libraries from launcher/build.bat.
// Only setupEnv runs. Never start, stop or connect to the installed shell.
#include "../../launcher/CaelestiaShell.cpp"
#include <iostream>

int main() {
    const std::wstring inherited(8192, L'x');
    const std::wstring dir = L"C:\\test\\" + std::wstring(180, L'a') + L"\\" + std::wstring(140, L'b');
    const std::wstring expected = L"C:/test/" + std::wstring(180, L'a') + L"/" + std::wstring(140, L'b');
    if (!SetEnvironmentVariableW(L"PATH", inherited.c_str()) ||
        !SetEnvironmentVariableW(L"XDG_RUNTIME_DIR", dir.c_str())) return 1;
    if (aeRuntimeDir() != expected || aeEnv(L"PATH") != inherited) return 2;

    // Use a private directory for the production folder creation path.
    wchar_t tmp[MAX_PATH + 1];
    const DWORD n = GetTempPathW(MAX_PATH + 1, tmp);
    if (!n || n > MAX_PATH) return 3;
    const std::wstring root = std::wstring(tmp, n) + L"aether-launch-test-" + std::to_wstring(GetCurrentProcessId());
    if (!SetEnvironmentVariableW(L"XDG_RUNTIME_DIR", root.c_str()) ||
        !SetEnvironmentVariableW(L"HYPRLAND_INSTANCE_SIGNATURE", L"") ||
        !CreateDirectoryW(root.c_str(), nullptr)) return 4;
    g_pkg = root;
    setupEnv();
    const bool ok = aeEnv(L"PATH") == root + L"\\qs;" + root + L"\\caelestia\\lib;" + inherited &&
                    aeEnv(L"HYPRLAND_INSTANCE_SIGNATURE") == L"aether" &&
                    aeEnv(L"XDG_RUNTIME_DIR") == aeRuntimeDir() && aeExists(root + L"\\hypr\\aether");
    const auto parent = root + L"\\" + std::wstring(140, L'a');
    const auto nested = parent + L"\\" + std::wstring(140, L'b');
    const auto metadata = nested + L"\\base.tsv";
    aeMkdirs(nested);
    if (!aeWriteAll(metadata, "initial") || !aeWriteAll(metadata, "updated") ||
        aeReadAll(metadata) != "updated" || aeReadSmall(metadata) != "updated") return 7;
    if (!DeleteFileW(aeLong(metadata).c_str()) || !RemoveDirectoryW(aeLong(nested).c_str()) ||
        !RemoveDirectoryW(aeLong(parent).c_str()) || !RemoveDirectoryW((root + L"\\hypr\\aether").c_str()) ||
        !RemoveDirectoryW((root + L"\\hypr").c_str()) || !RemoveDirectoryW(root.c_str())) return 5;
    if (!ok) return 6;
    std::cout << "PASS launcher environment and IPC folders\n";
}
