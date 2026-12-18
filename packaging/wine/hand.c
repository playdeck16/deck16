/* SPDX-License-Identifier: GPL-3.0-only
 *
 * Lets a controller do what a game leaves to the mouse. UT4 knows the
 * controller in a match, but its menus do not:
 *
 *   hand.exe <program.exe>
 *
 * While the pointer shows, the left stick moves it, the lower button
 * clicks, the right button is Escape and the right stick turns the wheel.
 * In the game the pointer is hidden and nothing is done. It also tells the
 * game when a controller is connected later: UT4 looks for one when it
 * starts and then only when Windows says that something has changed.
 *
 * Runs in the same Wine beside the game and ends with it. Built by
 * scripts/build-dmg.sh, started by crates/core/src/wine.rs. */

#include <windows.h>
#include <dbt.h>
#include <math.h>
#include <tlhelp32.h>
#include <xinput.h>

/* A slow Mac takes its time until a large game is there. */
#define WAIT_FOR_IT 180000
#define EVERY 8
/* Asking for a controller that is not there takes long. */
#define LOOK_FOR_IT 1000
/* Of the way of a stick, where it counts as let go. */
#define REST 0.16
/* Heights of the window in a second, with the stick all the way. */
#define FASTEST 1.1
/* Dots that stay free at the top of the window. */
#define EDGE 8
/* Notches of the wheel in a second. */
#define WHEEL 14.0

static DWORD process;
static HWND window;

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

static BOOL CALLBACK tell(HWND found, LPARAM unused)
{
    DWORD owner;
    (void)unused;
    GetWindowThreadProcessId(found, &owner);
    if (owner == process && IsWindowVisible(found))
        PostMessageA(found, WM_DEVICECHANGE, DBT_DEVNODES_CHANGED, 0);
    return TRUE;
}

/* The window in front, if it is the game's. */
static HWND in_front(void)
{
    DWORD owner = 0;
    HWND front = GetForegroundWindow();
    if (!front)
        return NULL;
    GetWindowThreadProcessId(front, &owner);
    return owner == process ? front : NULL;
}

static BOOL pointer_shows(void)
{
    CURSORINFO pointer = { .cbSize = sizeof pointer };
    return GetCursorInfo(&pointer) && (pointer.flags & CURSOR_SHOWING) && pointer.hCursor;
}

#ifdef DECK16_TEST
/* For trying it without a hand: what the game's own test library reads. */
#include <stdio.h>
static DWORD ask(DWORD which, XINPUT_STATE *state)
{
    int b = 0xFFFF, lx = 0, ly = 0, rx = 0, ry = 0, l = 0, r = 0;
    FILE *file = fopen(getenv("DECK16_TEST_HAND"), "r");
    if (file) {
        if (fscanf(file, "%x %d %d %d %d %d %d", &b, &lx, &ly, &rx, &ry, &l, &r) != 7)
            b = 0xFFFF;
        fclose(file);
    }
    if (which || b == 0xFFFF)
        return ERROR_DEVICE_NOT_CONNECTED;
    state->Gamepad = (XINPUT_GAMEPAD){ b, l, r, lx, ly, rx, ry };
    return ERROR_SUCCESS;
}
#else
#define ask XInputGetState
#endif

/* Leaves out the middle and is gentle near it. */
static void ease(double *x, double *y)
{
    double length = hypot(*x, *y), wanted;
    if (length < REST) {
        *x = *y = 0;
        return;
    }
    wanted = pow((fmin(length, 1) - REST) / (1 - REST), 1.7);
    *x *= wanted / length;
    *y *= wanted / length;
}

static void mouse(DWORD what, LONG wheel)
{
    INPUT input = { .type = INPUT_MOUSE };
    input.mi.dwFlags = what;
    input.mi.mouseData = (DWORD)wheel;
    SendInput(1, &input, sizeof input);
}

static void escape(BOOL down)
{
    INPUT input = { .type = INPUT_KEYBOARD };
    input.ki.wVk = VK_ESCAPE;
    input.ki.wScan = (WORD)MapVirtualKeyA(VK_ESCAPE, 0);
    input.ki.dwFlags = down ? 0 : KEYEVENTF_KEYUP;
    SendInput(1, &input, sizeof input);
}

int WINAPI WinMain(HINSTANCE self, HINSTANCE none, LPSTR program, int show)
{
    DWORD began = GetTickCount(), before, looked = 0, alive = 0;
    /* Which controller it is, or none yet. */
    DWORD pad = XUSER_MAX_COUNT;
    double at_x = 0, at_y = 0, turned = 0;
    BOOL clicked = FALSE, went_back = FALSE;
    WORD last = 0;
    (void)self, (void)none, (void)show;

    if (!*program)
        return 2;
    while (!(process = running(program))) {
        if (GetTickCount() - began > WAIT_FOR_IT)
            return 1;
        Sleep(300);
    }
    timeBeginPeriod(1);
    before = GetTickCount();
    for (;; Sleep(EVERY)) {
        XINPUT_STATE state = { 0 };
        DWORD now = GetTickCount();
        double passed = fmin((now - before) / 1000.0, 0.05), x, y, none_x = 0, wheel;
        BOOL menu;
        WORD pressed;
        before = now;
        if (now - alive > 2000) {
            alive = now;
            if (running(program) != process)
                return 0;
        }
        if (pad == XUSER_MAX_COUNT) {
            DWORD which;
            if (looked && now - looked < LOOK_FOR_IT) {
                Sleep(100);
                continue;
            }
            for (which = 0; which < XUSER_MAX_COUNT; which++)
                if (ask(which, &state) == ERROR_SUCCESS) {
                    pad = which;
                    break;
                }
            if (pad == XUSER_MAX_COUNT) {
                looked = GetTickCount();
                continue;
            }
            /* Was not there when the game began. */
            EnumWindows(tell, 0);
        } else if (ask(pad, &state) != ERROR_SUCCESS) {
            pad = XUSER_MAX_COUNT;
            ZeroMemory(&state, sizeof state);
        }
        window = in_front();
        menu = window && pointer_shows();
        pressed = state.Gamepad.wButtons;
        x = state.Gamepad.sThumbLX / 32767.0;
        y = -state.Gamepad.sThumbLY / 32767.0;
        wheel = state.Gamepad.sThumbRY / 32767.0;
        ease(&x, &y);
        ease(&none_x, &wheel);

        if (menu && (x != 0 || y != 0)) {
            POINT there;
            RECT room;
            GetWindowRect(window, &room);
            GetCursorPos(&there);
            /* The mouse may have moved it meanwhile. */
            if (fabs(there.x - at_x) > 1.5 || fabs(there.y - at_y) > 1.5) {
                at_x = there.x;
                at_y = there.y;
            }
            at_x += x * FASTEST * (room.bottom - room.top) * passed;
            at_y += y * FASTEST * (room.bottom - room.top) * passed;
            at_x = fmax(room.left, fmin(room.right - 1, at_x));
            /* At the very top the Mac would show its menu bar. */
            at_y = fmax(room.top + EDGE, fmin(room.bottom - 1, at_y));
            SetCursorPos((int)at_x, (int)at_y);
        }
        if (menu && wheel != 0) {
            turned += wheel * WHEEL * passed;
            if (fabs(turned) >= 1) {
                mouse(MOUSEEVENTF_WHEEL, turned > 0 ? WHEEL_DELTA : -WHEEL_DELTA);
                turned -= turned > 0 ? 1 : -1;
            }
        }
        /* Only what is pressed while a menu is open, and always let go. */
        if (menu && (pressed & ~last & XINPUT_GAMEPAD_A)) {
            mouse(MOUSEEVENTF_LEFTDOWN, 0);
            clicked = TRUE;
        } else if (clicked && !(pressed & XINPUT_GAMEPAD_A)) {
            mouse(MOUSEEVENTF_LEFTUP, 0);
            clicked = FALSE;
        }
        if (menu && (pressed & ~last & XINPUT_GAMEPAD_B)) {
            escape(TRUE);
            went_back = TRUE;
        } else if (went_back && !(pressed & XINPUT_GAMEPAD_B)) {
            escape(FALSE);
            went_back = FALSE;
        }
        last = pressed;
        /* Nothing to do but to see a menu open again. */
        if (!menu)
            Sleep(40);
#ifdef DECK16_TEST
        {
            static int count;
            if (count++ % 30 == 0) {
                FILE *out = fopen(getenv("DECK16_TEST_OUT"), "a");
                POINT there;
                CURSORINFO c = { .cbSize = sizeof c };
                GetCursorInfo(&c);
                GetCursorPos(&there);
                if (out) {
                    fprintf(out, "front %d pointer %lx %p menu %d at %ld %ld pad %lu b %x\n", window != NULL,
                            c.flags, (void *)c.hCursor, menu, there.x, there.y, pad, pressed);
                    fclose(out);
                }
            }
        }
#endif
    }
}
