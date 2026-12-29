// SPDX-License-Identifier: GPL-3.0-only
//
// Lets Unreal on Linux run the commands it is given at its start.
//
// Its starter (version 227k) keeps the line it was started with in a place
// the engine hands out again while it starts. By the time it looks for
// "-exec=", another text stands there, and the file with the commands is
// never opened: read in the program, and seen in a debugger. This stands
// before the function that looks, and answers that one question with the line
// as the system has it. Everything else goes on to the engine unchanged.

#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include "splash.h"

// int Parse(const wchar_t *line, const wchar_t *what, FString &value)
#define PARSE "_Z5ParsePKwS0_R7FString"
typedef int (*Parse)(const wchar_t *, const wchar_t *, void *);

int parse(const wchar_t *line, const wchar_t *what, void *value) __asm__(PARSE);

static const wchar_t *started_with(void) {
    static wchar_t line[1024];
    FILE *file = fopen("/proc/self/cmdline", "rb");
    if (!file) return NULL;
    // What is asked for is a plain name. Anything else ends the line here
    // sooner than it is read wrong.
    size_t length = 0;
    for (int c; length < 1023 && (c = fgetc(file)) != EOF && c < 128; length++)
        line[length] = c ? c : L' ';
    fclose(file);
    line[length] = 0;
    return line;
}

__attribute__((visibility("default")))
int parse(const wchar_t *line, const wchar_t *what, void *value) {
    static Parse engine;
    if (!engine) engine = (Parse)dlsym(RTLD_NEXT, PARSE);
    if (!engine) return 0;
    if (what && !wcscmp(what, L"EXEC=")) {
        const wchar_t *whole = started_with();
        if (whole) line = whole;
    }
    return engine(line, what, value);
}
