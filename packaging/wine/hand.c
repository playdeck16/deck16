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
 * On Windows it also helps the older games, which know no triggers:
 *
 *   hand.exe <program.exe> keys <across> <down>
 *
 * The left trigger is the key F23 and the right one F24 while the game is in
 * front. Both games have names for these keys, and keyboards do not have them.
 * And their menus: they draw a pointer of their own in a full screen, and hold
 * the mouse in a menu as they do in a fight, so nothing outside tells the two
 * apart. The game itself knows. Its library names the list of all its objects
 * and what their parts are called, so it is asked by name whether a menu is
 * open, reading only. A game that answers nothing costs no more than that.
 *
 * The first Unreal Tournament turns by the same for every picture it shows
 * while a stick is held, so four times as fast with four times as many. With
 * the last two numbers the right stick is a mouse for it: as many counts in a
 * second, all the way to the side and down.
 *
 * Runs in the same Wine beside the game and ends with it. Built by
 * scripts/build-dmg.sh, started by crates/core/src/wine.rs. */

#include <windows.h>
#include <dbt.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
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
/* How far a trigger is pulled to count, and to count as let go. */
#define PULLED 60
#define LET_GO 30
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

/* What a running game notes for itself, read from outside. */
typedef ULONGLONG Place;

/* Where things are within the objects of a game. The first is that of the
 * first engine in 32 bits, the second that of Unreal Tournament 2004 in 64. */
static const struct Layout {
    WORD machine;
    DWORD list, outer, name, kind, place, bit, letters;
    const char *objects, *names;
    /* The bit that says a menu is open, what it belongs to, and how the class
     * of the one object is called at its end that has it. */
    const WCHAR *open, *of, *keeper;
} layouts[] = {
    { IMAGE_FILE_MACHINE_I386, 0x78, 0x18, 0x20, 0x24, 0x48, 0x5C, 12,
      "?GObjObjects@UObject@@0V?$TArray@PAVUObject@@@@A", "?Names@FName@@0V?$TArray@PAUFNameEntry@@@@A",
      L"bUWindowActive", L"WindowConsole", L"Console" },
    { IMAGE_FILE_MACHINE_AMD64, 0x88, 0x38, 0x44, 0x48, 0x7C, 0xB8, 16,
      "?GObjObjects@UObject@@0V?$TArray@PEAVUObject@@@@A", "?Names@FName@@0V?$TArray@PEAUFNameEntry@@@@A",
      L"bActive", L"Interaction", L"GUIController" },
};
#define MOST_OBJECTS 400000
/* How long a search for the menu that came to nothing is left alone. */
#define SEARCH_AGAIN 3000

static HANDLE game;
static const struct Layout *lies;
static Place core, objects, all_names, names, menu_word;
static DWORD menu_bit;

static BOOL look(Place where, void *to, SIZE_T size)
{
    SIZE_T got = 0;
    return where && ReadProcessMemory(game, (const void *)(ULONG_PTR)where, to, size, &got) && got == size;
}

static DWORD word(Place where)
{
    DWORD found = 0;
    look(where, &found, sizeof found);
    return found;
}

/* The size of a pointer in the game. */
static SIZE_T wide(void)
{
    return lies->machine == IMAGE_FILE_MACHINE_AMD64 ? 8 : 4;
}

static Place pointer(Place where)
{
    Place found = 0;
    look(where, &found, wide());
    return found;
}

/* Where the library of the game keeps what it offers under this name. */
static Place offered(const char *name)
{
    Place list = core + word(core + word(core + 0x3C) + lies->list);
    DWORD count = word(list + 24), at;
    Place places = core + word(list + 28), all = core + word(list + 32), order = core + word(list + 36);
    char found[96];
    SIZE_T size = strlen(name) + 1;
    if (size > sizeof found || count > 0xFFFF)
        return 0;
    for (at = 0; at < count; at++) {
        WORD number = 0;
        if (look(core + word(all + 4 * at), found, size) && !memcmp(found, name, size)
            && look(order + 2 * at, &number, sizeof number))
            return core + word(places + 4 * number);
    }
    return 0;
}

/* Finds the library with the objects, and how the game lays them out. */
static BOOL find_core(void)
{
    MODULEENTRY32 part;
    Place header;
    WORD machine = 0;
    SIZE_T at;
    HANDLE all = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, process);
    if (all == INVALID_HANDLE_VALUE)
        return FALSE;
    part.dwSize = sizeof part;
    if (Module32First(all, &part)) {
        do {
            if (!lstrcmpiA(part.szModule, "Core.dll"))
                core = (Place)(ULONG_PTR)part.modBaseAddr;
        } while (!core && Module32Next(all, &part));
    }
    CloseHandle(all);
    if (!core)
        return FALSE;
    header = core + word(core + 0x3C);
    look(header + 4, &machine, sizeof machine);
    for (at = 0; at < sizeof layouts / sizeof *layouts; at++) {
        if (layouts[at].machine == machine) {
            lies = &layouts[at];
            objects = offered(lies->objects);
            all_names = offered(lies->names);
        }
    }
    return TRUE;
}

/* The name of an object, or how it ends. */
static BOOL called(Place object, const WCHAR *name, BOOL end)
{
    WCHAR found[48] = { 0 };
    SIZE_T size = sizeof found - sizeof *found;
    Place letters;
    int more;
    if (!object)
        return FALSE;
    letters = pointer(names + wide() * word(object + lies->name)) + lies->letters;
    /* The last name may lie at the end of what can be read. */
    while (size && !look(letters, found, size))
        size /= 2;
    more = lstrlenW(found) - lstrlenW(name);
    return (end ? more >= 0 : !more) && !lstrcmpW(found + more, name);
}

/* Finds the note of an open menu: a bit of the one object that has it. */
static BOOL find_menu(void)
{
    static BYTE list[MOST_OBJECTS * 8];
    DWORD count, at, place = 0, bit = 0;
#define OBJECT(at) (wide() == 8 ? ((Place *)list)[at] : ((DWORD *)list)[at])
    if (!core && !find_core())
        return FALSE;
    if (!lies || !objects || !all_names)
        return FALSE;
    /* Both lists move when they grow. */
    names = pointer(all_names);
    count = word(objects + wide());
    if (!count || count > MOST_OBJECTS || !look(pointer(objects), list, count * wide()))
        return FALSE;
    for (at = 0; at < count && !bit; at++) {
        if (called(OBJECT(at), lies->open, FALSE)
            && called(pointer(OBJECT(at) + lies->outer), lies->of, FALSE)) {
            place = word(OBJECT(at) + lies->place);
            bit = word(OBJECT(at) + lies->bit);
        }
    }
    if (!bit || !place || place > 0x4000)
        return FALSE;
    for (at = 0; at < count; at++) {
        if (OBJECT(at) && called(pointer(OBJECT(at) + lies->kind), lies->keeper, TRUE)) {
            menu_word = OBJECT(at) + place;
            menu_bit = bit;
            return TRUE;
        }
    }
    return FALSE;
#undef OBJECT
}

/* Whether the game says that a menu of its own is open. */
static BOOL own_menu(DWORD now)
{
    static DWORD searched;
    if (!menu_word) {
        if (searched && now - searched < SEARCH_AGAIN)
            return FALSE;
        searched = now;
        if (!game)
            game = OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, FALSE, process);
        if (!game || !find_menu())
            return FALSE;
    }
    return (word(menu_word) & menu_bit) != 0;
}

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

/* A way of the mouse, for a pointer the game draws itself. */
static void push(LONG x, LONG y)
{
    INPUT input = { .type = INPUT_MOUSE };
    input.mi.dwFlags = MOUSEEVENTF_MOVE;
    input.mi.dx = x;
    input.mi.dy = y;
    SendInput(1, &input, sizeof input);
}

static void mouse(DWORD what, LONG wheel)
{
    INPUT input = { .type = INPUT_MOUSE };
    input.mi.dwFlags = what;
    input.mi.mouseData = (DWORD)wheel;
    SendInput(1, &input, sizeof input);
}

static void key(WORD which, BOOL down)
{
    INPUT input = { .type = INPUT_KEYBOARD };
    input.ki.wVk = which;
    input.ki.wScan = (WORD)MapVirtualKeyA(which, 0);
    input.ki.dwFlags = down ? 0 : KEYEVENTF_KEYUP;
    SendInput(1, &input, sizeof input);
}

int WINAPI WinMain(HINSTANCE self, HINSTANCE none, LPSTR program, int show)
{
    DWORD began = GetTickCount(), before, looked = 0, alive = 0;
    /* Which controller it is, or none yet. */
    DWORD pad = XUSER_MAX_COUNT;
    double at_x = 0, at_y = 0, turned = 0, way_x = 0, way_y = 0;
    double across = 0, down = 0;
    BOOL clicked = FALSE, went_back = FALSE, keys = FALSE, held[2] = { FALSE, FALSE };
    char *more;
    WORD last = 0;
    (void)self, (void)none, (void)show;

    if (!*program)
        return 2;
    more = strstr(program, " keys");
    if (more) {
        char *rest = more + 5;
        *more = 0;
        keys = TRUE;
        across = strtod(rest, &rest);
        down = strtod(rest, &rest);
    }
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
        BOOL menu, own;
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
        own = keys && window && own_menu(now);
        menu = own || (window && !keys && pointer_shows());
        pressed = state.Gamepad.wButtons;
        x = state.Gamepad.sThumbLX / 32767.0;
        y = -state.Gamepad.sThumbLY / 32767.0;
        wheel = state.Gamepad.sThumbRY / 32767.0;
        ease(&x, &y);
        ease(&none_x, &wheel);

        if (own && (x != 0 || y != 0)) {
            RECT room;
            GetClientRect(window, &room);
            way_x += x * FASTEST * room.bottom * passed;
            way_y += y * FASTEST * room.bottom * passed;
            push((LONG)way_x, (LONG)way_y);
            way_x -= (LONG)way_x;
            way_y -= (LONG)way_y;
        } else if (menu && (x != 0 || y != 0)) {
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
        if (keys && window && !own && (across != 0 || down != 0)) {
            double turn = state.Gamepad.sThumbRX / 32767.0, tilt = -state.Gamepad.sThumbRY / 32767.0;
            ease(&turn, &tilt);
            if (turn != 0 || tilt != 0) {
                way_x += turn * across * passed;
                way_y += tilt * down * passed;
                push((LONG)way_x, (LONG)way_y);
                way_x -= (LONG)way_x;
                way_y -= (LONG)way_y;
            }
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
            key(VK_ESCAPE, TRUE);
            went_back = TRUE;
        } else if (went_back && !(pressed & XINPUT_GAMEPAD_B)) {
            key(VK_ESCAPE, FALSE);
            went_back = FALSE;
        }
        if (keys) {
            BYTE pulled[2] = { state.Gamepad.bLeftTrigger, state.Gamepad.bRightTrigger };
            int side;
            for (side = 0; side < 2; side++) {
                BOOL now_down = window && pulled[side] > (held[side] ? LET_GO : PULLED);
                if (now_down != held[side])
                    key(side ? VK_F24 : VK_F23, now_down);
                held[side] = now_down;
            }
        }
        last = pressed;
        /* Nothing to do but to see a menu open again. */
        if (!menu && !(keys && window))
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
