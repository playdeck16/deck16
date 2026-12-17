/* SPDX-License-Identifier: GPL-3.0-only
 *
 * Lays the window of a game on one screen, without a frame, so that it
 * fills it. For games that put a full screen on the main screen of the Mac
 * whatever they are told, such as those of the fourth Unreal engine: they
 * are started in a window, and this does the rest from inside the same Wine.
 *
 *   place.exe <program.exe> <left> <top> <width> <height>
 *
 * Built by scripts/build-dmg.sh, started by crates/core/src/wine.rs. */

#include <windows.h>
#include <stdlib.h>
#include <tlhelp32.h>

/* A slow Mac takes its time until the first window of a large game. */
#define WAIT_FOR_IT 180000
/* The game sizes its window once more when it has read its settings. Later
 * than this it is the player who does it, and that is left alone. */
#define KEEP_IT 20000

static DWORD process;
static HWND window;
static LONG largest;

static BOOL CALLBACK look(HWND found, LPARAM unused)
{
    DWORD owner;
    RECT at;
    LONG area;
    (void)unused;
    GetWindowThreadProcessId(found, &owner);
    if (owner != process || !IsWindowVisible(found) || GetWindow(found, GW_OWNER))
        return TRUE;
    GetWindowRect(found, &at);
    area = (at.right - at.left) * (at.bottom - at.top);
    if (area > largest) {
        largest = area;
        window = found;
    }
    return TRUE;
}

static DWORD running(const char *program)
{
    PROCESSENTRY32 entry;
    DWORD found = 0;
    HANDLE all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (all == INVALID_HANDLE_VALUE)
        return 0;
    entry.dwSize = sizeof entry;
    if (Process32First(all, &entry)) {
        do {
            if (!lstrcmpiA(entry.szExeFile, program))
                found = entry.th32ProcessID;
        } while (!found && Process32Next(all, &entry));
    }
    CloseHandle(all);
    return found;
}

int main(int count, char **words)
{
    const LONG frame = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    DWORD began = GetTickCount(), first = 0;
    int left, top, width, height;
    if (count != 6)
        return 2;
    left = atoi(words[2]);
    top = atoi(words[3]);
    width = atoi(words[4]);
    height = atoi(words[5]);
    for (;; Sleep(200)) {
        DWORD now = GetTickCount();
        RECT at;
        LONG style;
        if (first ? now - first > KEEP_IT : now - began > WAIT_FOR_IT)
            return first ? 0 : 1;
        process = running(words[1]);
        if (!process) {
            if (first)
                return 0;
            continue;
        }
        window = NULL;
        /* Smaller ones only say that the game is loading. */
        largest = 640 * 360;
        EnumWindows(look, 0);
        if (!window)
            continue;
        if (!first)
            first = now;
        GetWindowRect(window, &at);
        style = GetWindowLongA(window, GWL_STYLE);
        if (!(style & WS_CAPTION) && at.left == left && at.top == top &&
            at.right - at.left == width && at.bottom - at.top == height)
            continue;
        SetWindowLongA(window, GWL_STYLE, (style & ~frame) | WS_POPUP);
        SetWindowPos(window, HWND_TOP, left, top, width, height,
                     SWP_FRAMECHANGED | SWP_SHOWWINDOW);
    }
}
