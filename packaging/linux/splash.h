// SPDX-License-Identifier: GPL-3.0-only
//
// Keeps the games drawing when their first picture goes.
//
// Unreal and Unreal Tournament show a small window with a picture while they
// start, and close it once they have begun to draw into the large one. With
// the SDL of today's systems that also takes away what they draw with, as SDL
// says itself when asked. Their newer renderer, the one of the levels above
// "Original", does not look again: it cannot build its next shader and ends
// with an error. So what was in use before a window closes is in use again
// after it.

#include <dlfcn.h>

__attribute__((visibility("default"))) void SDL_DestroyWindow(void *window) {
    void (*destroy)(void *), *(*its_window)(void), *(*its_context)(void);
    int (*use)(void *, void *);
    *(void **)&destroy = dlsym(RTLD_NEXT, "SDL_DestroyWindow");
    *(void **)&its_window = dlsym(RTLD_NEXT, "SDL_GL_GetCurrentWindow");
    *(void **)&its_context = dlsym(RTLD_NEXT, "SDL_GL_GetCurrentContext");
    *(void **)&use = dlsym(RTLD_NEXT, "SDL_GL_MakeCurrent");
    if (!destroy) return;
    void *drawn = its_window && its_context && use ? its_window() : 0;
    void *with = drawn ? its_context() : 0;
    destroy(window);
    if (with && drawn != window && !its_context()) use(drawn, with);
}
