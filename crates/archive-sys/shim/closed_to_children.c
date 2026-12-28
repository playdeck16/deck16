/* SPDX-License-Identifier: GPL-3.0-only */

/* See closed_to_children.h. */
#ifdef _WIN32

#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <windows.h>

/* A name in UTF-8, as Deck16 gives them: C:\Users can hold any letter, and
 * _open() only knows those of the system's code page. Names from inside a
 * cabinet can be in that, and are then taken as they are. */
static int open_file(const char *name, int flags)
{
    int length = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, name, -1, NULL, 0);
    wchar_t *wide = length > 0 ? malloc(length * sizeof(wchar_t)) : NULL;
    int number;

    if (!wide)
        return _open(name, flags, _S_IREAD | _S_IWRITE);
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, name, -1, wide, length);
    number = _wopen(wide, flags, _S_IREAD | _S_IWRITE);
    free(wide);
    return number;
}

/* unshield only reads and writes whole files: "rb" and "wb". */
FILE *deck16_fopen(const char *name, const char *modes)
{
    int writes = modes[0] == 'w';
    int flags = _O_BINARY | _O_NOINHERIT
        | (writes ? _O_WRONLY | _O_CREAT | _O_TRUNC : _O_RDONLY);
    int number = open_file(name, flags);
    FILE *file;

    if (number < 0)
        return NULL;
    file = _fdopen(number, writes ? "wb" : "rb");
    if (!file)
        _close(number);
    return file;
}

#else
typedef int deck16_nothing_here;
#endif
