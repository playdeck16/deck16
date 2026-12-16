// SPDX-License-Identifier: GPL-3.0-only
//
// What "scripts/fresh-test-app.sh" lets the test app start: it sets the home
// the app is to use and then becomes the app. The home is the first line of
// "fresh-home" in the app's resources. A script cannot do this: macOS does
// not let an app start with the system's shell.

#include <limits.h>
#include <mach-o/dyld.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#ifndef PROGRAM
#error "say which program to start: -DPROGRAM='\"deck16\"'"
#endif

int main(int argc, char **argv) {
    (void)argc;
    char found[PATH_MAX];
    uint32_t size = sizeof found;
    char folder[PATH_MAX];
    if (_NSGetExecutablePath(found, &size) != 0 || !realpath(found, folder)) return 70;
    char *slash = strrchr(folder, '/');
    if (!slash) return 70;
    *slash = 0;

    char path[PATH_MAX + 32];
    snprintf(path, sizeof path, "%s/../Resources/fresh-home", folder);
    FILE *file = fopen(path, "r");
    char home[PATH_MAX];
    if (!file || !fgets(home, sizeof home, file)) return 71;
    fclose(file);
    home[strcspn(home, "\r\n")] = 0;
    // Better not to start than to start in the user's own home.
    if (home[0] != '/' || home[1] == 0) return 71;
    if (setenv("HOME", home, 1) != 0 || setenv("DECK16_ONLY_HOME", "1", 1) != 0) return 71;

    snprintf(path, sizeof path, "%s/%s", folder, PROGRAM);
    argv[0] = path;
    execv(path, argv);
    return 72;
}
