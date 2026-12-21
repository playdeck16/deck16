// SPDX-License-Identifier: GPL-3.0-only

// The mouse in RPCS3 and PCSX2, on a Mac.
//
// While a game has the mouse, they put the pointer back into the middle of
// their window after every step and take the way from there. Qt does that by
// sending an event of the mouse, which macOS drops without a word unless the
// program that started them may control the computer. The pointer then
// stays where it is, and the view turns on and on. Moving the pointer itself
// needs no permission, so that is done instead.

#import <CoreGraphics/CoreGraphics.h>
#include <stdlib.h>

static void post(CGEventTapLocation tap, CGEventRef event) {
    if (event && CGEventGetType(event) == kCGEventMouseMoved) {
        CGWarpMouseCursorPosition(CGEventGetLocation(event));
        // Otherwise the mouse would rest for a quarter of a second.
        CGAssociateMouseAndMouseCursorPosition(true);
        return;
    }
    CGEventPost(tap, event);
}

__attribute__((used, section("__DATA,__interpose"))) static const struct {
    const void *new;
    const void *old;
} exchanges[] = {{(const void *)post, (const void *)CGEventPost}};

__attribute__((constructor)) static void begin(void) { unsetenv("DYLD_INSERT_LIBRARIES"); }
