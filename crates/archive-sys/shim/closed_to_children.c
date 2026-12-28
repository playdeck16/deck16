/* SPDX-License-Identifier: GPL-3.0-only */

/* See closed_to_children.h. */
#ifdef _WIN32

#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <sys/stat.h>

/* unshield only reads and writes whole files: "rb" and "wb". */
FILE *deck16_fopen(const char *name, const char *modes)
{
    int writes = modes[0] == 'w';
    int flags = _O_BINARY | _O_NOINHERIT
        | (writes ? _O_WRONLY | _O_CREAT | _O_TRUNC : _O_RDONLY);
    int number = _open(name, flags, _S_IREAD | _S_IWRITE);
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
