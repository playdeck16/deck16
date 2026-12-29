// SPDX-License-Identifier: GPL-3.0-only
//
// Counts the pictures Unreal Tournament and Unreal Tournament 2004 show on
// Linux, as packaging/mac/meter.m does on a Mac. Deck16 loads this before the
// game it starts for a measurement, see crates/core/src/measure.rs. The actor
// that counts on Windows cannot: the clock of the games has seconds here that
// begin at another moment than their milliseconds, and runs backwards.
//
// Every picture ends with SDL handing it to the screen, and that call goes
// through here. Once the pictures come without a gap for a while, so after
// everything is loaded, the time of each is noted. Then the result is
// written and the game is asked to end, as if its window had been closed.

#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include "splash.h"

// SDL calls it so in both its versions.
static const uint32_t QUIT = 0x100;
// A pause this long is a map being loaded.
static const double GAP = 1.0;
enum { MOST = 1 << 20 };

static struct {
    bool on, done;
    double warm, long_enough;
    char result[1024];
    double since, before, began;
    float *took;
    size_t count;
} meter;

static double seconds(void) {
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    return time.tv_sec + time.tv_nsec / 1e9;
}

static int longest_first(const void *a, const void *b) {
    float one = *(const float *)a, other = *(const float *)b;
    return one < other ? 1 : one > other ? -1 : 0;
}

// The one the game has loaded: the third, or the second.
static void *in_sdl(const char *name) {
    void *library = dlopen("libSDL3.so.0", RTLD_NOW | RTLD_NOLOAD);
    void *second = dlopen("libSDL2-2.0.so.0", RTLD_NOW | RTLD_NOLOAD);
    // Where the second is there, it may only be a way to the third.
    void *found = second || library ? dlsym(second ? second : library, name) : NULL;
    return found ? found : dlsym(RTLD_NEXT, name);
}

static void finish(double now) {
    meter.done = true;
    double all = now - meter.began;
    qsort(meter.took, meter.count, sizeof *meter.took, longest_first);
    // The slowest hundredth of the pictures, as if all were like them.
    size_t few = meter.count / 100 > 0 ? meter.count / 100 : 1;
    double slow = 0;
    for (size_t i = 0; i < few; i++) slow += meter.took[i];
    char half[sizeof meter.result + 8];
    snprintf(half, sizeof half, "%s.part", meter.result);
    FILE *file = fopen(half, "w");
    if (file) {
        fprintf(file, "{\"average\":%.1f,\"low\":%.1f,\"pictures\":%zu,\"seconds\":%.1f}\n",
            meter.count / all, few / slow, meter.count, all);
        if (fclose(file) == 0) rename(half, meter.result);
    }
    free(meter.took);
    meter.took = NULL;
    int (*push)(void *) = (int (*)(void *))in_sdl("SDL_PushEvent");
    if (push) {
        uint32_t event[32] = { QUIT };
        push(event);
    }
}

static void picture(void) {
    if (!meter.on || meter.done) return;
    double now = seconds();
    double took = now - meter.before;
    bool gap = meter.before == 0 || took > GAP;
    meter.before = now;
    if (!meter.began) {
        if (gap) {
            meter.since = now;
        } else if (now - meter.since >= meter.warm) {
            meter.began = now;
        }
        return;
    }
    if (meter.count < MOST) meter.took[meter.count++] = (float)took;
    if (now - meter.began >= meter.long_enough || meter.count == MOST) finish(now);
}

// The second SDL says nothing here, the third whether it went well.
__attribute__((visibility("default"))) int SDL_GL_SwapWindow(void *window) {
    static int (*swap)(void *);
    if (!swap) swap = (int (*)(void *))in_sdl("SDL_GL_SwapWindow");
    int said = swap ? swap(window) : 0;
    picture();
    return said;
}

// "seconds to wait, seconds to measure, file for the result"
__attribute__((constructor)) static void begin(void) {
    const char *wish = getenv("DECK16_METER");
    if (!wish || sscanf(wish, "%lf %lf %1023[^\n]", &meter.warm, &meter.long_enough, meter.result) != 3) return;
    meter.took = malloc(MOST * sizeof *meter.took);
    meter.on = meter.took != NULL;
}
