// SPDX-License-Identifier: GPL-3.0-only
//
// Unreal Tournament and Unreal Tournament 2004 look for controllers once,
// when they start, and take what is there at that moment. macOS names the
// connected controllers a moment after a program has asked for the first
// time, and only to one that lets its run loop turn, which these games do
// later. So they find none. Loaded before the game begins, this asks first
// and waits for the answer: about 20 ms.

#import <Foundation/Foundation.h>
#import <GameController/GameController.h>

// Deck16 only loads this when it sees a controller. One that is switched off
// at the wrong moment must not hold the game.
static const CFTimeInterval LONGEST = 1.5;

__attribute__((constructor)) static void wait_for_controllers(void) {
    // The game's own children have no use for it.
    unsetenv("DYLD_INSERT_LIBRARIES");
    @autoreleasepool {
        CFAbsoluteTime until = CFAbsoluteTimeGetCurrent() + LONGEST;
        while (GCController.controllers.count == 0 && CFAbsoluteTimeGetCurrent() < until) {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, true);
        }
    }
}
