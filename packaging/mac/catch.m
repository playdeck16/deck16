// SPDX-License-Identifier: GPL-3.0-only

// The mouse in Flycast, on a Mac.
//
// Unreal Tournament for the Dreamcast takes a mouse, but Flycast hands over
// its way only while it holds the pointer, and that has to be asked for with
// Control and Option. Here a click into the picture asks, as in any other
// game. The same two keys let go again, or Flycast's own menu.

#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>

// What its window is called while it holds the pointer, and otherwise the
// name of the game after the dash.
static NSString *const HELD = @"Flycast - mouse capture";
static NSString *const OTHERWISE = @"Flycast - ";

static void press(NSWindow *window, unsigned short key, NSUInteger flags) {
    NSEvent *event = [NSEvent keyEventWithType:NSEventTypeFlagsChanged
                                      location:NSZeroPoint
                                 modifierFlags:flags
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:window.windowNumber
                                       context:nil
                                    characters:@""
                   charactersIgnoringModifiers:@""
                                     isARepeat:NO
                                       keyCode:key];
    if (event) [NSApp postEvent:event atStart:NO];
}

static NSEvent *clicked(NSEvent *event) {
    NSWindow *window = event.window ?: NSApp.keyWindow;
    NSString *title = window.title;
    if (![title hasPrefix:OTHERWISE] || [title isEqualToString:HELD]) return event;
    if (!NSPointInRect(event.locationInWindow, window.contentLayoutRect)) return event;
    NSUInteger control = NSEventModifierFlagControl | NX_DEVICELCTLKEYMASK;
    NSUInteger option = NSEventModifierFlagOption | NX_DEVICELALTKEYMASK;
    press(window, kVK_Control, control);
    press(window, kVK_Option, control | option);
    press(window, kVK_Option, control);
    press(window, kVK_Control, 0);
    return event;
}

__attribute__((constructor)) static void begin(void) {
    unsetenv("DYLD_INSERT_LIBRARIES");
    dispatch_async(dispatch_get_main_queue(), ^{
        [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown
                                              handler:^(NSEvent *event) { return clicked(event); }];
    });
}
