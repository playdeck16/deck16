/* SPDX-License-Identifier: GPL-3.0-only
 *
 * Lays the window of a game on one screen, without a frame, so that it
 * fills it. For games that put a full screen on the main screen of the Mac
 * whatever they are told, such as those of the fourth Unreal engine: they
 * are started in a window, and this does the rest from inside the same Wine.
 *
 *   place.exe <program.exe> <left> <top> <width> <height>
 *
 * With the word "again" after the numbers it goes on for as long as the game
 * is there, and waits for it when it ends to start itself anew.
 *
 * With the word "always" it goes on for as long as the game is there as
 * well, and ends with it: for a game that sizes its window anew long after
 * its start. UT4 does with every map it loads: 1920 by 1080 is wider than
 * the main screen of a MacBook, and it takes the largest size that would fit
 * there, wherever its window is.
 *
 * With the word "moved" the window keeps its frame and its size and is only
 * put into the middle of that screen, once: a game started in a window opens
 * on the main screen of the Mac whatever it is told, and some in its corner.
 *
 * And puts right what UT3 gets wrong on a Mac, in its memory only; its file
 * stays as it is. Without the four numbers that is all it does:
 *
 *   place.exe <program.exe>
 *
 * Built by scripts/build-dmg.sh, started by crates/core/src/wine.rs. */

#include <windows.h>
#include <stdlib.h>
#include <string.h>
#include <tlhelp32.h>

/* A slow Mac takes its time until the first window of a large game. */
#define WAIT_FOR_IT 180000
/* The game sizes its window once more when it has read its settings, UT4
 * only after it has logged in, which takes a busy Mac half a minute. Later
 * than this it is the player who does it, and that is left alone. */
#define KEEP_IT 60000
/* How long a game that starts itself anew may be gone. */
#define GONE 4000
/* UT4 is not done when its window has changed: it sizes what it draws a
 * moment later. Laid in between, its world stayed drawn for the smaller
 * window, in three of four tries. So a window that was laid once is laid
 * again only when it has stood as the game left it for this long. */
#define LET_IT 600

/* A few bytes of a game that are changed once it is loaded, found by what
 * stands around them, so that another edition is left alone. */
struct mend {
    const char *program;
    BYTE old[10];
    BYTE new[10];
    /* Only for a window that is laid over the screen. */
    BOOL laid;
    BOOL done;
};

static struct mend mends[] = {
    /* UT3 gives its window a frame again whenever its size changes, and the
     * two would take turns: it asks for a window without one. */
    {"UT3.exe",
     {0x25, 0x00, 0x00, 0xFC, 0xFF, 0x05, 0x00, 0x00, 0xCF, 0x00},
     {0x25, 0x00, 0x00, 0xFC, 0xFF, 0xB8, 0x00, 0x00, 0x08, 0x80},
     TRUE, FALSE},
    /* It has room for sixteen network adapters and a Mac has more. Asking
     * for them fails then, and it empties the saved password it has just
     * read: it keeps it. */
    {"UT3.exe",
     {0x85, 0xDB, 0x75, 0x0F, 0x8B, 0x0E, 0x51, 0x53, 0x55, 0xE8},
     {0x85, 0xDB, 0xEB, 0x0F, 0x8B, 0x0E, 0x51, 0x53, 0x55, 0xE8},
     FALSE, FALSE},
};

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

/* Changes what there is to change in the program, once it can be read.
 * Nothing is written where the bytes are not found exactly once. */
static void mend(const char *program, BOOL laid)
{
    const size_t all = sizeof mends / sizeof *mends, length = sizeof mends->old;
    HANDLE game = NULL;
    MEMORY_BASIC_INFORMATION part;
    BYTE *text = NULL, *at;
    SIZE_T got = 0;
    size_t i, k;
    static int tries;
    if (tries == 50)
        return;
    for (i = 0; i < all; i++)
        if (!mends[i].done && !lstrcmpiA(program, mends[i].program) && (laid || !mends[i].laid))
            break;
    if (i == all)
        return;
    tries++;
    game = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_VM_WRITE |
                           PROCESS_VM_OPERATION, FALSE, process);
    if (!game)
        return;
    /* The code of a program of that time lies where it was built for. */
    at = (BYTE *)0x401000;
    if (VirtualQueryEx(game, at, &part, sizeof part) && part.State == MEM_COMMIT &&
        part.RegionSize < 64 << 20 && (text = malloc(part.RegionSize)) &&
        ReadProcessMemory(game, part.BaseAddress, text, part.RegionSize, &got)) {
        for (i = 0; i < all; i++) {
            size_t found = 0, where = 0;
            if (mends[i].done || lstrcmpiA(program, mends[i].program) || (mends[i].laid && !laid))
                continue;
            for (k = 0; k + length <= got; k++)
                if (text[k] == mends[i].old[0] && !memcmp(text + k, mends[i].old, length)) {
                    found++;
                    where = k;
                }
            if (found == 1) {
                DWORD before;
                at = (BYTE *)part.BaseAddress + where;
                VirtualProtectEx(game, at, length, PAGE_EXECUTE_READWRITE, &before);
                WriteProcessMemory(game, at, mends[i].new, length, NULL);
                VirtualProtectEx(game, at, length, before, &before);
                FlushInstructionCache(game, at, length);
            }
            /* Not there: perhaps not loaded yet. */
            mends[i].done = found > 0;
        }
    }
    free(text);
    CloseHandle(game);
}

int main(int count, char **words)
{
    const LONG frame = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    DWORD began = GetTickCount(), first = 0, seen = 0, last = 0, since = 0;
    int left, top, width, height;
    BOOL again = FALSE, moved = FALSE, always = FALSE, laid = FALSE;
    RECT was = {0, 0, 0, 0};
    int word;
    for (word = 6; word < count; word++) {
        if (!lstrcmpA(words[word], "again"))
            again = TRUE;
        else if (!lstrcmpA(words[word], "always"))
            always = TRUE;
        else if (!lstrcmpA(words[word], "moved"))
            moved = TRUE;
        else
            return 2;
    }
    if (count == 2) {
        for (; GetTickCount() - began < WAIT_FOR_IT; Sleep(100))
            if ((process = running(words[1]))) {
                /* Tried a few times: its code may not be there yet. */
                for (first = 0; first < 50; first++, Sleep(100))
                    mend(words[1], FALSE);
                return 0;
            }
        return 1;
    }
    if (count < 6)
        return 2;
    left = atoi(words[2]);
    top = atoi(words[3]);
    width = atoi(words[4]);
    height = atoi(words[5]);
    for (;; Sleep(200)) {
        DWORD now = GetTickCount();
        RECT at;
        LONG style;
        if (!again && (first ? !always && now - first > KEEP_IT : now - began > WAIT_FOR_IT))
            return first ? 0 : 1;
        /* Once it has settled there is no hurry, unless it has just moved. */
        if (always && first && now - first > KEEP_IT && !since)
            Sleep(300);
        process = running(words[1]);
        if (!process) {
            if (again ? now - (seen ? seen : began) > (seen ? GONE : WAIT_FOR_IT) : first != 0)
                return 0;
            continue;
        }
        seen = now;
        if (again) {
            if (process != last)
                first = 0;
            last = process;
            if (first && now - first > KEEP_IT)
                continue;
        }
        mend(words[1], !moved);
        window = NULL;
        /* Smaller ones only say that the game is loading. */
        largest = 640 * 360;
        EnumWindows(look, 0);
        /* One the player has put away is left there. */
        if (!window || IsIconic(window))
            continue;
        if (!first)
            first = now;
        GetWindowRect(window, &at);
        if (moved) {
            /* Each window once: where the player puts it afterwards it stays. */
            static HWND put;
            LONG wide = at.right - at.left, high = at.bottom - at.top;
            if (window != put)
                SetWindowPos(window, HWND_TOP, left + (width - wide) / 2,
                             top + (height - high) / 2, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
            put = window;
            continue;
        }
        style = GetWindowLongA(window, GWL_STYLE);
        if (!(style & WS_CAPTION) && at.left == left && at.top == top &&
            at.right - at.left == width && at.bottom - at.top == height) {
            since = 0;
            continue;
        }
        if (always && laid) {
            now = GetTickCount();
            if (!since || memcmp(&at, &was, sizeof at)) {
                was = at;
                since = now ? now : 1;
                continue;
            }
            if (now - since < LET_IT)
                continue;
        }
        since = 0;
        laid = TRUE;
        SetWindowLongA(window, GWL_STYLE, (style & ~frame) | WS_POPUP);
        SetWindowPos(window, HWND_TOP, left, top, width, height,
                     SWP_FRAMECHANGED | SWP_SHOWWINDOW);
    }
}
