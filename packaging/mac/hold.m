// SPDX-License-Identifier: GPL-3.0-only

// The pointer of a game that runs with Wine, on a Mac.
//
// In a fight such a game hides the pointer and asks Windows to keep it in
// its window. Wine keeps macOS's pointer in that area and tells the game how
// far the mouse went once the pointer stands at its edge, but only at an
// edge behind which neither the area nor a screen goes on. A game asks for a
// point or two more than its window, and beside a second screen that is a
// place on that screen: there Wine told the game the same place again and
// again, and the view stood still for as long as the mouse went that way.
// Deck16 puts the pointer back from outside as well, but behind a game macOS
// lets Deck16 wait a tenth of a second and more.
//
// So this is done where nothing waits, in the game itself. While the game
// hides the pointer, the mouse is taken from the pointer altogether, as the
// games made for the Mac do: the pointer stands still. Wine wants to know
// where the pointer is all the same, so a pointer that exists only here is
// moved by what the mouse does, kept in the area the game asked for, and
// every event of the mouse is given that place before Wine reads it. Wine
// then does what it would do with a pointer macOS had kept. While the
// pointer is seen, in the menus, it is only kept on the screen the game
// fills. Control and Option let it go until the next click into the game,
// as they do in Deck16.
//
// Wine's driver for the Mac is made to load this beside itself, see
// crates/core/src/wine.rs. It asks the driver for a few things by name, and
// does nothing at all if the driver does not know them.

#import <AppKit/AppKit.h>
#import <objc/message.h>
#import <objc/runtime.h>
#include <stdio.h>
#include <stdlib.h>

/// Smaller windows only say that the game is loading.
static const CGFloat SMALLEST[2] = {640, 360};
/// So much of a screen a window covers that fills it.
static const CGFloat FILLS[2] = {0.98, 0.93};

static IMP sent, put;
static Class game_window;
static id driver;
static ptrdiff_t hidden_at = -1, absolute_at = -1;
static Ivar keeper;
/// How Wine is told to keep the pointer in an area, and to stop it.
static SEL keep, give;
static BOOL can_keep;
/// The area Wine was told here without the game having asked for any.
static CGRect ours;
/// The last area Wine was told, and what it made of it.
static CGRect wanted, got;
/// The mouse is taken from the pointer.
static BOOL held;
/// Where Wine is told the pointer is, while the real one stands still.
static CGPoint told;
/// Control and Option were pressed.
static BOOL let_go;
static FILE *notes;

static void note(const char *what, CGPoint at) {
    if (!notes) {
        return;
    }
    fprintf(notes, "%.3f %s %.0f,%.0f\n", [[NSProcessInfo processInfo] systemUptime], what, at.x,
            at.y);
    fflush(notes);
}

/// Where one of the driver's own yes-or-no values is kept, -1 if it has none.
static ptrdiff_t place_of(Class class, const char *name) {
    Ivar value = class_getInstanceVariable(class, name);
    const char *kind = value ? ivar_getTypeEncoding(value) : NULL;
    BOOL plain = kind && (kind[0] == 'B' || kind[0] == 'c') && !kind[1];
    return plain ? ivar_getOffset(value) : -1;
}

static BOOL hides_pointer(void) {
    return *((BOOL *)((char *)(__bridge void *)driver + hidden_at));
}

/// Lets the game take where the pointer is from the next move, not how far
/// it went: the two have gone apart.
static void tell_where(void) {
    if (absolute_at >= 0) {
        *((BOOL *)((char *)(__bridge void *)driver + absolute_at)) = YES;
    }
}

static CGPoint pointer(void) {
    CGEventRef event = CGEventCreate(NULL);
    CGPoint at = event ? CGEventGetLocation(event) : CGPointZero;
    if (event) {
        CFRelease(event);
    }
    return at;
}

/// The nearest place in an area. Its right and lower edges are no longer in
/// it, as Wine counts.
static CGPoint within(CGRect area, CGPoint at) {
    return CGPointMake(fmax(CGRectGetMinX(area), fmin(at.x, CGRectGetMaxX(area) - 1)),
                       fmax(CGRectGetMinY(area), fmin(at.y, CGRectGetMaxY(area) - 1)));
}

/// The area the game has asked Windows to keep the pointer in, if it has.
static BOOL asked_for(CGRect *area) {
    id keeps = keeper ? object_getIvar(driver, keeper) : nil;
    @try {
        if (![[keeps valueForKey:@"clippingCursor"] boolValue]) {
            return NO;
        }
        *area = [[keeps valueForKey:@"cursorClipRect"] rectValue];
        return area->size.width >= 1 && area->size.height >= 1;
    } @catch (NSException *unknown) {
        return NO;
    }
}

static void release(void) {
    if (!held) {
        return;
    }
    // What the game never asked for ends with the fight.
    CGRect asked;
    if (can_keep && !CGRectIsEmpty(ours) && asked_for(&asked) && CGRectEqualToRect(asked, ours)) {
        ((void (*)(id, SEL))objc_msgSend)(driver, give);
    }
    ours = CGRectZero;
    // The pointer comes back where the game thinks it is.
    CGWarpMouseCursorPosition(told);
    CGAssociateMouseAndMouseCursorPosition(true);
    held = NO;
    tell_where();
    note("free", told);
}

/// The screen an area fills, counted from the upper left as the pointer is.
static BOOL filled(CGRect area, CGRect *screen) {
    CGDirectDisplayID all[16];
    uint32_t count = 0;
    CGPoint middle = CGPointMake(CGRectGetMidX(area), CGRectGetMidY(area));
    if (CGGetActiveDisplayList(16, all, &count) != kCGErrorSuccess || count < 2) {
        return NO;
    }
    for (uint32_t i = 0; i < count; i++) {
        CGRect one = CGDisplayBounds(all[i]);
        if (CGRectContainsPoint(one, middle) && area.size.width >= one.size.width * FILLS[0] &&
            area.size.height >= one.size.height * FILLS[1]) {
            *screen = one;
            return YES;
        }
    }
    return NO;
}

/// The same event at another place.
static NSEvent *at_place(NSEvent *event, CGPoint place) {
    CGEventRef first = [event CGEvent];
    CGEventRef second = first ? CGEventCreateCopy(first) : NULL;
    if (!second) {
        return event;
    }
    CGEventSetLocation(second, place);
    NSEvent *moved = [NSEvent eventWithCGEvent:second];
    CFRelease(second);
    return moved ? moved : event;
}

/// What Wine gets to see of an event of the mouse.
static NSEvent *look(NSEvent *event, BOOL moves) {
    NSWindow *window = [NSApp isActive] ? [NSApp keyWindow] : nil;
    if (window) {
        NSRect inner = [window contentRectForFrameRect:[window frame]];
        BOOL game = [window isKindOfClass:game_window] && inner.size.width >= SMALLEST[0] &&
                    inner.size.height >= SMALLEST[1];
        if (!game || let_go) {
            window = nil;
        }
    }
    if (!window) {
        release();
        return event;
    }
    // The system counts upwards from the lower edge of the first screen, the
    // pointer downwards from its upper edge.
    NSRect inner = [window contentRectForFrameRect:[window frame]];
    CGFloat top = NSMaxY([[[NSScreen screens] firstObject] frame]);
    CGRect area = CGRectMake(inner.origin.x, top - NSMaxY(inner), inner.size.width,
                             inner.size.height);
    if (hides_pointer()) {
        CGRect asked;
        if (asked_for(&asked)) {
            // Only what lies in the window: Wine drops what is beside it.
            CGRect both = CGRectIntersection(asked, area);
            if (!CGRectIsNull(both) && both.size.width >= 1 && both.size.height >= 1) {
                area = both;
            }
        }
        // Wine passes on how far the mouse went only at the edge of the area
        // it knows, and where no other screen follows. A game asks for a
        // point or two more than its window, and some ask for nothing: then
        // a turn towards the other screen ended at the edge. So Wine is told
        // the area that is kept here.
        BOOL had = asked_for(&asked);
        BOOL same = had && (CGRectEqualToRect(asked, area) ||
                            (CGRectEqualToRect(area, wanted) && CGRectEqualToRect(asked, got)));
        if (can_keep && !same) {
            BOOL done = ((BOOL(*)(id, SEL, CGRect))objc_msgSend)(driver, keep, area);
            // Wine may make something else of it; asking again changes nothing.
            wanted = area;
            got = asked_for(&asked) ? asked : CGRectZero;
            if (done && !had) {
                ours = got;
            }
            note(done ? "kept" : "not kept", area.origin);
        }
        if (asked_for(&asked) && CGRectContainsRect(area, asked)) {
            area = asked;
        }
        if (!held) {
            told = within(area, pointer());
            CGWarpMouseCursorPosition(told);
            CGAssociateMouseAndMouseCursorPosition(false);
            held = YES;
            note("held", told);
        } else if (moves) {
            told = CGPointMake(told.x + [event deltaX], told.y + [event deltaY]);
        }
        told = within(area, told);
        return at_place(event, told);
    }
    release();
    CGRect screen;
    CGPoint at = pointer();
    if (!moves || !filled(area, &screen) || CGRectContainsPoint(screen, at)) {
        return event;
    }
    CGPoint to = within(CGRectInset(screen, 1, 1), at);
    CGWarpMouseCursorPosition(to);
    // Otherwise the mouse would rest for a quarter of a second.
    CGAssociateMouseAndMouseCursorPosition(true);
    tell_where();
    note("edge", at);
    return event;
}

static NSEvent *see(NSEvent *event) {
    const NSEventModifierFlags both = NSEventModifierFlagControl | NSEventModifierFlagOption;
    switch ([event type]) {
    case NSEventTypeFlagsChanged:
        if (([event modifierFlags] & both) == both && !let_go) {
            let_go = YES;
            release();
        }
        return event;
    case NSEventTypeLeftMouseDown:
        // A click into the game takes the pointer again.
        if (let_go && [[event window] isKindOfClass:game_window]) {
            let_go = NO;
        }
        return look(event, NO);
    case NSEventTypeLeftMouseUp:
    case NSEventTypeRightMouseDown:
    case NSEventTypeRightMouseUp:
    case NSEventTypeOtherMouseDown:
    case NSEventTypeOtherMouseUp:
    case NSEventTypeScrollWheel:
        return look(event, NO);
    case NSEventTypeMouseMoved:
    case NSEventTypeLeftMouseDragged:
    case NSEventTypeRightMouseDragged:
    case NSEventTypeOtherMouseDragged:
        return look(event, YES);
    default:
        return event;
    }
}

static void pass(id self, SEL _cmd, NSEvent *event) {
    ((void (*)(id, SEL, NSEvent *))sent)(self, _cmd, see(event));
}

/// The game says where the pointer should be. Wine puts it there and gives
/// the mouse back to it, so it is taken again, and from there it goes on.
static BOOL place(id self, SEL _cmd, CGPoint where) {
    BOOL done = ((BOOL(*)(id, SEL, CGPoint))put)(self, _cmd, where);
    if (held) {
        if (done) {
            told = pointer();
        }
        CGAssociateMouseAndMouseCursorPosition(false);
    }
    return done;
}

/// `NO` as long as Wine has not set itself up.
static BOOL begin(void) {
    Class knows = objc_getClass("WineApplicationController");
    game_window = objc_getClass("WineWindow");
    SEL shared = NSSelectorFromString(@"sharedController");
    SEL places = NSSelectorFromString(@"setCursorPosition:");
    if (!NSApp) {
        return NO;
    }
    if (!knows || !game_window || ![knows respondsToSelector:shared]) {
        return YES;
    }
    hidden_at = place_of(knows, "cursorHidden");
    absolute_at = place_of(knows, "forceNextMouseMoveAbsolute");
    keeper = class_getInstanceVariable(knows, "clipCursorHandler");
    Method puts = class_getInstanceMethod(knows, places);
    // What it takes and gives has to be what is expected here.
    char *gives = puts ? method_copyReturnType(puts) : NULL;
    BOOL fits = gives && (gives[0] == 'B' || gives[0] == 'c') && !gives[1] &&
                method_getNumberOfArguments(puts) == 3;
    free(gives);
    if (hidden_at < 0 || !fits) {
        return YES;
    }
    driver = ((id (*)(id, SEL))objc_msgSend)(knows, shared);
    if (!driver) {
        return YES;
    }
    const char *file = getenv("DECK16_HOLD_NOTES");
    if (file && *file) {
        notes = fopen(file, "a");
    }
    keep = NSSelectorFromString(@"startClippingCursor:");
    give = NSSelectorFromString(@"stopClippingCursor");
    Method keeps = class_getInstanceMethod(knows, keep);
    can_keep = keeps && method_getNumberOfArguments(keeps) == 3 &&
               class_getInstanceMethod(knows, give) && keeper;
    put = method_getImplementation(puts);
    if (!class_addMethod(knows, places, (IMP)place, method_getTypeEncoding(puts))) {
        method_setImplementation(puts, (IMP)place);
    }
    Class app = [NSApp class];
    Method way = class_getInstanceMethod(app, @selector(sendEvent:));
    sent = method_getImplementation(way);
    if (!class_addMethod(app, @selector(sendEvent:), (IMP)pass, method_getTypeEncoding(way))) {
        method_setImplementation(way, (IMP)pass);
    }
    NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
    [center addObserverForName:NSApplicationDidResignActiveNotification
                        object:nil
                         queue:[NSOperationQueue mainQueue]
                    usingBlock:^(NSNotification *unused) {
                      (void)unused;
                      release();
                    }];
    [center addObserverForName:NSApplicationDidBecomeActiveNotification
                        object:nil
                         queue:[NSOperationQueue mainQueue]
                    usingBlock:^(NSNotification *unused) {
                      (void)unused;
                      let_go = NO;
                    }];
    note("begun", CGPointZero);
    return YES;
}

/// Wine sets itself up a while after its driver is loaded. Programs of Wine
/// that never show a window never do.
static void try_later(int tries) {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 4), dispatch_get_main_queue(), ^{
      if (!begin() && tries > 0) {
          try_later(tries - 1);
      }
    });
}

__attribute__((constructor)) static void load(void) {
    try_later(240);
}
