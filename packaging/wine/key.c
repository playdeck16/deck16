/* SPDX-License-Identifier: GPL-3.0-only
 *
 * Puts the key of UT3 into the form the game keeps it in. The game never
 * writes its key down as it is: it has Windows lock it for this one user,
 * together with the number of the network adapter, and only what was locked
 * the same way can it open again.
 *
 *   key.exe  <  the key, as the game wants it  >  what belongs in its settings
 *
 * The key comes through the pipe, so that it stands in no list of programs.
 * It has to be a 32-bit program like the game: how many adapters fit where
 * it looks for them depends on that.
 *
 * On Windows it also writes down what the setups of old games would:
 *
 *   key.exe note  <  the place, and then names and values by turns
 *
 * They would write below the software of the whole machine. Without the rights
 * for that Windows keeps a copy for the one user, and shows it to old programs
 * in place of the real one. But only what an old program has written itself:
 * the same values put into that copy by Deck16 are there, and no game finds
 * them. This program is old enough: 32 bits, and it says nothing about what it
 * was made for. What lies there from Deck16's own hand is written anew.
 *
 * Built by scripts/build-dmg.sh, started by crates/core/src/wine.rs. */

#define _WIN32_WINNT 0x0600
#include <winsock2.h>
#include <windows.h>
#include <iphlpapi.h>
#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

/* As much room as the game has: sixteen adapters. */
#define ROOM 0x2880
/* The longest key it reads back, and the longest locked one. */
#define LONGEST 19
#define LOCKED 256

#define MACHINE L"SOFTWARE\\"
#define FOR_ONE L"Software\\Classes\\VirtualStore\\MACHINE\\SOFTWARE\\Wow6432Node\\"
#define ASIDE L"Software\\Deck16-aside"

/* Whether the topmost part of the place is there for this user and an old
 * program does not find it; then all of it is written as one would. */
static void mend(const WCHAR *place)
{
    WCHAR below[600], copy[700];
    HKEY key, aside;
    size_t end = wcscspn(place, L"\\");

    if (end > 200)
        return;
    swprintf(below, 600, MACHINE L"%.*ls", (int)end, place);
    swprintf(copy, 700, FOR_ONE L"%.*ls", (int)end, place);
    if (!RegOpenKeyExW(HKEY_LOCAL_MACHINE, below, 0, KEY_READ, &key)) {
        RegCloseKey(key);
        return;
    }
    if (RegOpenKeyExW(HKEY_CURRENT_USER, copy, 0, KEY_READ, &key))
        return;
    RegDeleteTreeW(HKEY_CURRENT_USER, ASIDE);
    if (RegCreateKeyExW(HKEY_CURRENT_USER, ASIDE, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &aside, NULL)) {
        RegCloseKey(key);
        return;
    }
    if (!RegCopyTreeW(key, NULL, aside)) {
        RegCloseKey(key);
        RegDeleteTreeW(HKEY_CURRENT_USER, copy);
        if (!RegCreateKeyExW(HKEY_LOCAL_MACHINE, below, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL)) {
            RegCopyTreeW(aside, NULL, key);
            RegCloseKey(key);
        }
    } else {
        RegCloseKey(key);
    }
    RegCloseKey(aside);
    RegDeleteTreeW(HKEY_CURRENT_USER, ASIDE);
}

/* The next text of the pipe; NULL after the last. */
static WCHAR *next(WCHAR **at, WCHAR *end)
{
    WCHAR *text = *at;
    size_t length;
    if (text >= end)
        return NULL;
    length = wcsnlen(text, end - text);
    *at = text + length + 1;
    return text;
}

static int note(void)
{
    static WCHAR all[8192];
    WCHAR place[600], *at = all, *end, *name, *value;
    HKEY key;
    LONG failed = 0;

    _setmode(_fileno(stdin), _O_BINARY);
    end = all + fread(all, sizeof *all, sizeof all / sizeof *all - 1, stdin);
    name = next(&at, end);
    if (!name || !*name || wcslen(name) > 400)
        return 2;
    mend(name);
    swprintf(place, 600, MACHINE L"%ls", name);
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, place, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL))
        return 1;
    while (!failed && (name = next(&at, end)) && (value = next(&at, end)))
        failed = RegSetValueExW(key, name, 0, REG_SZ, (const BYTE *)value,
                                (DWORD)((wcslen(value) + 1) * sizeof *value));
    RegCloseKey(key);
    return failed ? 1 : 0;
}

int main(int count, char **words)
{
    static union {
        IP_ADAPTER_INFO first;
        BYTE room[ROOM];
    } adapters;
    IP_ADAPTER_INFO *one;
    ULONG size = sizeof adapters;
    char key[LONGEST + 2];
    DWORD with[2] = {0, 0}, i;
    DATA_BLOB plain, more, locked;
    size_t length;

    if (count == 2 && !strcmp(words[1], "note"))
        return note();
    length = fread(key, 1, sizeof key, stdin);
    if (!length || length > LONGEST)
        return 2;
    /* The first adapter whose number is short enough. A Mac often has more
     * adapters than there is room for; then the game goes on without. */
    if (GetAdaptersInfo(&adapters.first, &size) == ERROR_SUCCESS)
        for (one = &adapters.first; one; one = one->Next)
            if (one->AddressLength <= sizeof with) {
                memcpy(with, one->Address, one->AddressLength);
                break;
            }
    with[0] ^= 0x004A6F65;
    with[1] ^= 0x47726166;

    plain.pbData = (BYTE *)key;
    plain.cbData = (DWORD)length;
    more.pbData = (BYTE *)with;
    more.cbData = sizeof with;
    if (!CryptProtectData(&plain, NULL, &more, NULL, NULL, CRYPTPROTECT_UI_FORBIDDEN, &locked))
        return 1;
    if (locked.cbData > LOCKED)
        return 3;
    for (i = 0; i < locked.cbData; i++)
        printf("%03d", locked.pbData[i]);
    return fflush(stdout) ? 1 : 0;
}
