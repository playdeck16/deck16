// SPDX-License-Identifier: GPL-3.0-only
//
// Counts the pictures Unreal Tournament and Unreal Tournament 2004 show on a
// Mac. Their own ways to measure give no result there: one writes nothing,
// the other stays black. Deck16 loads this into the copies it starts for a
// measurement, see crates/core/src/measure.rs.
//
// Every picture ends with SDL handing it to the screen, and that call goes
// through here. Once the pictures come without a gap for a while, so after
// everything is loaded, the time of each is noted. Then the result is
// written and the game is asked to end, as if its window had been closed.

#import <Foundation/Foundation.h>
#import <dlfcn.h>
#import <mach/mach_time.h>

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
    static mach_timebase_info_data_t base;
    if (!base.denom) {
        mach_timebase_info(&base);
    }
    return (double)mach_absolute_time() * base.numer / base.denom / 1e9;
}

static int longest_first(const void *a, const void *b) {
    float one = *(const float *)a, other = *(const float *)b;
    return one < other ? 1 : one > other ? -1 : 0;
}

static void finish(double now) {
    meter.done = true;
    double all = now - meter.began;
    qsort(meter.took, meter.count, sizeof *meter.took, longest_first);
    // The slowest hundredth of the pictures, as if all were like them.
    size_t few = meter.count / 100 > 0 ? meter.count / 100 : 1;
    double slow = 0;
    for (size_t i = 0; i < few; i++) {
        slow += meter.took[i];
    }
    char half[sizeof meter.result + 8];
    snprintf(half, sizeof half, "%s.part", meter.result);
    FILE *file = fopen(half, "w");
    if (file) {
        fprintf(file, "{\"average\":%.1f,\"low\":%.1f,\"pictures\":%zu,\"seconds\":%.1f}\n",
            meter.count / all, few / slow, meter.count, all);
        if (fclose(file) == 0) {
            rename(half, meter.result);
        }
    }
    free(meter.took);
    meter.took = NULL;
    int (*push)(void *) = (int (*)(void *))dlsym(RTLD_DEFAULT, "SDL_PushEvent");
    if (push) {
        uint32_t event[32] = { QUIT };
        push(event);
    }
}

static void picture(void) {
    if (!meter.on || meter.done) {
        return;
    }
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
    if (meter.count < MOST) {
        meter.took[meter.count++] = (float)took;
    }
    if (now - meter.began >= meter.long_enough || meter.count == MOST) {
        finish(now);
    }
}

extern int SDL_GL_SwapWindow(void *window) __attribute__((weak_import));

static int swap(void *window) {
    int said = SDL_GL_SwapWindow(window);
    picture();
    return said;
}

__attribute__((used, section("__DATA,__interpose"))) static const struct {
    const void *with, *instead_of;
} exchanges[] = {
    { (const void *)swap, (const void *)SDL_GL_SwapWindow },
};

// "seconds to wait, seconds to measure, file for the result"
__attribute__((constructor)) static void begin(void) {
    const char *wish = getenv("DECK16_METER");
    if (!wish || sscanf(wish, "%lf %lf %1023[^\n]", &meter.warm, &meter.long_enough, meter.result) != 3) {
        return;
    }
    meter.took = malloc(MOST * sizeof *meter.took);
    meter.on = meter.took != NULL;
}
