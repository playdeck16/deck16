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
 * Built by scripts/build-dmg.sh, started by crates/core/src/wine.rs. */

#include <winsock2.h>
#include <windows.h>
#include <iphlpapi.h>
#include <stdio.h>
#include <string.h>

/* As much room as the game has: sixteen adapters. */
#define ROOM 0x2880
/* The longest key it reads back, and the longest locked one. */
#define LONGEST 19
#define LOCKED 256

int main(void)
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
    size_t length = fread(key, 1, sizeof key, stdin);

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
