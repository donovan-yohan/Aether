// Windows native gate only: build as a GUI subsystem executable and register a plain
// argument-free Start menu shortcut in the isolated test account. No scripts/children.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

namespace {
LRESULT CALLBACK fixtureWindow(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_DESTROY) {
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int) {
    const wchar_t* className = L"AetherWorkspaceDirectFixture";
    WNDCLASSW wc {};
    wc.hInstance = instance;
    wc.lpszClassName = className;
    wc.lpfnWndProc = fixtureWindow;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
    if (!RegisterClassW(&wc)) return 1;

    // Deliberately try the primary display: on a secondary-monitor launch the ownership
    // seam must select the reserved WM workspace, not infer it from this initial rectangle.
    auto hwnd = CreateWindowExW(0, className, L"Aether direct workspace fixture", WS_OVERLAPPEDWINDOW,
        40, 70, 650, 380, nullptr, nullptr, instance, nullptr);
    if (!hwnd) return 2;
    ShowWindow(hwnd, SW_SHOWNORMAL);
    UpdateWindow(hwnd);

    MSG message {};
    int result = 0;
    while ((result = GetMessageW(&message, nullptr, 0, 0)) > 0) {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    return result < 0 ? 3 : 0;
}
