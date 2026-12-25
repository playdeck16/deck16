// SPDX-License-Identifier: GPL-3.0-only

// The pointer of a game that runs with Wine, on a Mac with a second screen.
//
// A game asks Windows to keep the pointer in an area, and Wine has macOS
// keep it there: in the part of the area that lies in the game's window,
// since macOS keeps a pointer only inside a window. But Wine remembers the
// whole area the game named, and by that one it tells whether the pointer
// stands at an edge, where it passes on how far the mouse went instead of
// where the pointer is. A game asks for a point or two more than its window.
// Beside a second screen that is a place on that screen, so at that edge
// Wine told the game the same place again and again, and the view stood
// still for as long as the mouse went that way.
//
// So Wine is given the area as macOS will keep it: what the game named, cut
// to the window. Then both know the same edges, on every side.
//
// And a game that fills a screen keeps the pointer on it whether it asks or
// not, as a game in full screen does on Windows. While the game does not
// ask, in its menus, macOS alone keeps the pointer in the window: Wine is
// told nothing and goes on telling the game where the pointer is. Were Wine
// told the window then, it would pass on how far the mouse went at the
// edges, while Windows knows of no edge there: its pointer would run on
// over the other screen and jump back by that screen's width.
//
// Such a game also has the Dock and the menu bar hidden by Wine, as Wine
// does by itself for a window over the whole screen: see covers_screen.
//
// And the pointer nobody is to see is not seen: see cover. macOS takes the
// picture of a pointer from a program only once the mouse has been moved in
// its window. A game that comes up below a pointer at rest, as when it is
// played with a controller, had the arrow of macOS in its picture until
// then, also in a fight, though it had Windows hide it.
//
// macOS keeps a pointer only for the program in front and its window that
// has the keyboard. With Command and Tab, or any other change of program,
// the pointer is free at once, and nothing has to be done for it here.
//
// And a game that keeps the pointer on one point, to take from the mouse only
// how far it went, is told all of that way: see mouse_moved.
//
// Apart from that nothing here changes what the mouse says or looks at the
// pointer again and again. It only chooses the area, when the game or Wine
// changes something.
// The pointer itself is moved in one case: the game comes to the front while
// the pointer is on the other screen, where macOS would leave it until the
// mouse is next moved. It is put into the window at once.
//
// Wine's driver for the Mac is made to load this beside itself, see
// crates/core/src/wine.rs. It asks the driver for a few things by name, and
// does nothing at all if the driver does not know them.

#import <AppKit/AppKit.h>
#import <objc/message.h>
#import <objc/runtime.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

/// How much of its screen a window has to cover to count as filling it: the
/// strip beside the camera of a MacBook stays free above a game.
static const CGFloat FILLS[2] = {0.98, 0.93};

static Class game_window;
static id driver;
/// What the driver did before for "keep the pointer in this area" and "stop
/// keeping it".
static IMP keeps, gives;
static SEL keep, give, front;
/// How the driver puts the pointer somewhere, if it can, and what it did
/// for that before.
static SEL put;
static IMP placed;
/// What the driver did before for "does this window cover a whole screen",
/// how it is asked whether a window has a shape of its own, and how it is
/// told to look again at what has to be hidden.
static IMP covers;
static SEL shaped, presents;
/// How macOS is asked to keep the pointer in a part of a window.
static SEL confine;
/// The game asked Windows to keep the pointer, and where.
static BOOL asked;
static CGRect named;
/// The game has no use for the system's pointer at all, Deck16 says.
static BOOL never;
/// What the driver did before for "hide the system's pointer", "show it
/// again" and "the mouse was moved"; whether the game had it hidden last;
/// and whether the mouse has not been moved since the game came up.
static IMP hides, shows, moves;
static BOOL unwanted, at_rest;
/// Where the driver notes that it will pass the next move on as the place of
/// the pointer, if it has such a note.
static Ivar as_place;
/// Up to how many points wide and high an area counts as one point: two
/// pixels are one point on a screen with two pixels to the point, and two
/// points on a plain one.
static const CGFloat ONE_POINT = 2;
/// The pointer is hidden from here.
static BOOL covered;
/// For looking at what happened: every change, if a file is named for it.
static FILE *notes;
static const char *noted;
static CGRect noted_area;

static void note(const char *what, CGRect area) {
    if (!notes || (what == noted && CGRectEqualToRect(area, noted_area))) {
        return;
    }
    noted = what;
    noted_area = area;
    fprintf(notes, "%.3f %d %s %.0f,%.0f %.0fx%.0f\n", [[NSProcessInfo processInfo] systemUptime],
            (int)getpid(), what, area.origin.x, area.origin.y, area.size.width, area.size.height);
    fflush(notes);
}

/// How far from the window's edges the pointer stays while the game asks for
/// nothing. At the last row or column of all the screens together Wine
/// takes a move for one against a wall and tells Windows how far the mouse
/// went instead of where the pointer is. Windows, asked to keep nothing,
/// then counts its own pointer on across the next screen while the real one
/// stands still, and a menu loses it. One point inside no move is such.
static const CGFloat WALL = 1;

/// Whether a window fills its screen the way a game in full screen does:
/// without a title bar. A window made as large as it goes has one.
static BOOL fills(NSWindow *window) {
    NSScreen *screen = [window screen];
    if (!screen || ![window isVisible] || ([window styleMask] & NSWindowStyleMaskTitled)) {
        return NO;
    }
    NSSize has = [window frame].size, whole = [screen frame].size;
    return has.width >= whole.width * FILLS[0] && has.height >= whole.height * FILLS[1];
}

/// Whether it keeps the pointer without being asked: beside another screen.
static BOOL holds(NSWindow *window) {
    return [[NSScreen screens] count] >= 2 && fills(window);
}

/// Where a window is, counted as the pointer is: downwards from the upper
/// edge of the first screen. The system counts upwards from its lower edge.
static CGRect place_of(NSWindow *window) {
    NSRect frame = [window frame];
    CGFloat top = NSMaxY([[[NSScreen screens] firstObject] frame]);
    return CGRectMake(frame.origin.x, top - NSMaxY(frame), frame.size.width, frame.size.height);
}

/// The window the pointer is kept in: the one of the game that has the
/// keyboard, since macOS keeps a pointer only in that one. Wine takes the
/// one that lies on top of all. A game with two windows can have the
/// keyboard in the lower one: then Wine's request went to a window in which
/// macOS keeps nothing, and the pointer was free.
static NSWindow *window_in_front(void) {
    NSWindow *typed_in = [NSApp keyWindow];
    if ([typed_in isKindOfClass:game_window] && [typed_in screen]) {
        return typed_in;
    }
    id window = ((id (*)(id, SEL))objc_msgSend)(driver, front);
    return [window isKindOfClass:game_window] ? window : nil;
}

/// Has macOS keep the pointer in the part of an area that lies in a window.
/// The area is counted as the pointer is, the window is asked in its own
/// way: from its lower left corner upwards.
static void keep_within(NSWindow *window, CGRect area) {
    CGFloat top = NSMaxY([[[NSScreen screens] firstObject] frame]);
    NSRect on_screen = NSMakeRect(area.origin.x, top - CGRectGetMaxY(area), area.size.width, area.size.height);
    NSRect part = NSIntersectionRect([window frame], on_screen);
    if (NSIsEmptyRect(part)) {
        return;
    }
    ((void (*)(id, SEL, NSRect))objc_msgSend)(window, confine, [window convertRectFromScreen:part]);
}

/// Wine hides the Dock and the menu bar while a window of the game covers a
/// whole screen. Laid below the camera of a MacBook a game leaves the strip
/// beside the camera free, so for Wine it covered nothing: a Dock that
/// waits hidden at the edge of the screen came out over the game whenever
/// the pointer touched that edge, also the pointer nobody sees in a fight,
/// and took what the mouse did there. Such a window counts as well.
static BOOL covers_screen(NSWindow *self, SEL _cmd) {
    if (((BOOL (*)(id, SEL))covers)(self, _cmd)) {
        return YES;
    }
    BOOL cut = [self respondsToSelector:shaped] && ((BOOL (*)(id, SEL))objc_msgSend)(self, shaped);
    return !cut && fills(self);
}

/// Hides the pointer the plain way while nobody is to see it, and shows it
/// again: only for the game in front, and only while its window fills a
/// screen. A window with a title bar keeps the system's pointer, and so does
/// a question of Windows in front of the game.
///
/// Two cases. A game that has no use for the system's pointer at all:
/// Unreal II draws its own in its menus and, in a window, which is what it
/// runs in here, has Windows show an arrow or a cross on the same spot; the
/// port of Unreal Championship 2 is played with keys alone and never hides
/// the arrow, which then stands in the picture of a fight.
///
/// And any game that had Windows hide the pointer while the mouse has not
/// been moved since it came up: Wine hides a pointer by giving macOS an
/// empty picture for it, and macOS takes no picture from a program before
/// the mouse was moved in its window. From the first move on Wine's own way
/// holds, and nothing is done here: hiding and showing the plain way costs
/// a game a picture each time, and some do it with every click.
static void cover(void) {
    BOOL none = NO;
    if (never || (at_rest && unwanted)) {
        none = [NSApp isActive] && fills(window_in_front());
    }
    if (none == covered) {
        return;
    }
    covered = none;
    if (none) {
        [NSCursor hide];
    } else {
        [NSCursor unhide];
    }
    note(none ? "pointer hidden" : "pointer shown", CGRectZero);
}

static void hide_it(id self, SEL _cmd) {
    unwanted = YES;
    ((void (*)(id, SEL))hides)(self, _cmd);
    cover();
}

static void show_again(id self, SEL _cmd) {
    unwanted = NO;
    ((void (*)(id, SEL))shows)(self, _cmd);
    cover();
}

/// After every click and every turn of the wheel Wine passes the next move
/// on as the place of the pointer instead of as the way the mouse went: a
/// click says where the pointer is, and Wine counts on from there. A pointer
/// the game keeps on one point is always in that place, so that move said
/// nothing, and the way the mouse went in it was lost. Counted in the port
/// of Unreal Championship, which takes only the way: of a turn of 8000
/// counts in two seconds, 7340 arrived with five clicks a second, and 8000
/// without a click. For such a pointer the note is taken away before Wine
/// looks at the move. There is no place to count on from: it cannot leave.
///
/// Then Wine: it gives macOS the picture, which counts from this move on.
static void mouse_moved(id self, SEL _cmd, NSEvent *move) {
    if (as_place && asked && named.size.width <= ONE_POINT && named.size.height <= ONE_POINT) {
        *((BOOL *)((char *)(__bridge void *)self + ivar_getOffset(as_place))) = NO;
    }
    ((void (*)(id, SEL, NSEvent *))moves)(self, _cmd, move);
    if (at_rest) {
        at_rest = NO;
        cover();
    }
}

/// macOS is asked to keep the pointer in a part of a window of the game, or
/// in none of it. A window that fills its screen keeps it in all of itself
/// instead of in nothing. Every such request of Wine comes through here, so
/// there is no moment in which the pointer of such a window is free.
static void confine_to(NSWindow *self, SEL _cmd, NSRect part) {
    if (NSIsEmptyRect(part) && holds(self)) {
        part = NSInsetRect([[self contentView] frame], WALL, WALL);
    }
    struct objc_super above = {self, class_getSuperclass(game_window)};
    ((void (*)(struct objc_super *, SEL, NSRect))objc_msgSendSuper)(&above, _cmd, part);
}

/// Puts the pointer into a window that keeps it, if the game has just come
/// to the front and the pointer is elsewhere. macOS keeps a pointer where it
/// is until the mouse moves, and a click before that would go to whatever
/// lies below it on the other screen.
static void bring_in(NSWindow *window) {
    if (!put || !holds(window) || ![NSApp isActive] || ![window isKeyWindow]) {
        return;
    }
    CGRect inside = CGRectInset(place_of(window), WALL, WALL);
    CGEventRef now = CGEventCreate(NULL);
    if (!now) {
        return;
    }
    CGPoint at = CGEventGetLocation(now);
    CFRelease(now);
    if (CGRectContainsPoint(inside, at)) {
        return;
    }
    // The nearest place in the window; its far edges are not part of it.
    at.x = fmax(CGRectGetMinX(inside), fmin(at.x, CGRectGetMaxX(inside) - 1));
    at.y = fmax(CGRectGetMinY(inside), fmin(at.y, CGRectGetMaxY(inside) - 1));
    note("brought in", CGRectMake(at.x, at.y, 0, 0));
    ((BOOL (*)(id, SEL, CGPoint))objc_msgSend)(driver, put, at);
}

/// A game that is not in front does not move the pointer: it belongs to the
/// program that is. On their way out of the front the games of the second
/// engine put it back where Windows said it was when they took it, and that
/// is the upper left corner of the first screen, whatever the user has laid
/// on that corner.
static BOOL put_there(id self, SEL _cmd, CGPoint at) {
    if (![NSApp isActive]) {
        note("not put", CGRectMake(at.x, at.y, 0, 0));
        return YES;
    }
    return ((BOOL (*)(id, SEL, CGPoint))placed)(self, _cmd, at);
}

/// Chooses what Wine is told, from what the game asked for and what its
/// window is like right now.
static BOOL settle(void) {
    NSWindow *window = window_in_front();
    cover();
    if (presents) {
        // Wine looks at that only when a window begins or ends to cover a
        // screen by its own count.
        ((void (*)(id, SEL, BOOL))objc_msgSend)(driver, presents, [NSApp isActive]);
    }
    if (asked) {
        CGRect area = named;
        if (window) {
            CGRect both = CGRectIntersection(named, place_of(window));
            if (!CGRectIsNull(both) && both.size.width >= 1 && both.size.height >= 1) {
                area = both;
            }
        }
        note("asked", area);
        BOOL done = ((BOOL (*)(id, SEL, CGRect))keeps)(driver, keep, area);
        if (window) {
            // Wine asked for its own window, and does not ask again while
            // the area stays the same. This one is asked for in any case.
            keep_within(window, area);
        }
        return done;
    }
    BOOL done = ((BOOL (*)(id, SEL))gives)(driver, give);
    if (window) {
        // Nothing for Wine; macOS keeps the pointer of a window that fills.
        ((void (*)(id, SEL, NSRect))objc_msgSend)(window, confine, NSZeroRect);
        note(holds(window) ? "window" : "free", place_of(window));
        bring_in(window);
    }
    return done;
}

static BOOL keep_in(id self, SEL _cmd, CGRect area) {
    (void)self;
    (void)_cmd;
    asked = YES;
    named = area;
    return settle();
}

static BOOL give_up(id self, SEL _cmd) {
    (void)self;
    (void)_cmd;
    asked = NO;
    return settle();
}

/// Puts `ours` in the place of what `class` does for `name`, if that takes
/// and gives what is expected here. Hands back what it did before.
static IMP in_place(Class class, SEL name, IMP ours, const char *gives_back, unsigned takes) {
    Method method = class_getInstanceMethod(class, name);
    if (!method || method_getNumberOfArguments(method) != takes) {
        return NULL;
    }
    char *back = method_copyReturnType(method);
    BOOL fits = back && strchr(gives_back, back[0]) && !back[1];
    free(back);
    if (!fits) {
        return NULL;
    }
    IMP before = method_getImplementation(method);
    if (!class_addMethod(class, name, ours, method_getTypeEncoding(method))) {
        method_setImplementation(method, ours);
    }
    return before;
}

/// `NO` as long as Wine has not set itself up.
static BOOL begin(void) {
    Class knows = objc_getClass("WineApplicationController");
    game_window = objc_getClass("WineWindow");
    SEL shared = NSSelectorFromString(@"sharedController");
    if (!NSApp) {
        return NO;
    }
    if (!knows || !game_window || ![knows respondsToSelector:shared]) {
        return YES;
    }
    keep = NSSelectorFromString(@"startClippingCursor:");
    give = NSSelectorFromString(@"stopClippingCursor");
    front = NSSelectorFromString(@"frontWineWindow");
    confine = NSSelectorFromString(@"setMouseConfinementRect:");
    Method confined = class_getInstanceMethod([NSWindow class], confine);
    // All of it or nothing: half of it would keep a pointer nobody frees.
    if (!class_getInstanceMethod(knows, keep) || !class_getInstanceMethod(knows, give) ||
        !class_getInstanceMethod(knows, front) || !confined ||
        method_getNumberOfArguments(confined) != 3 ||
        class_getInstanceMethod(game_window, confine) != confined) {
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
    SEL putting = NSSelectorFromString(@"setCursorPosition:");
    placed = in_place(knows, putting, (IMP)put_there, "Bc", 3);
    if (placed) {
        put = putting;
    }
    // The window first: from here on one that fills keeps its pointer.
    if (!class_addMethod(game_window, confine, (IMP)confine_to, method_getTypeEncoding(confined))) {
        return YES;
    }
    keeps = in_place(knows, keep, (IMP)keep_in, "Bc", 3);
    gives = in_place(knows, give, (IMP)give_up, "Bc", 2);
    if (!keeps || !gives) {
        // Not as expected: what was put in place is taken out again.
        if (keeps) {
            method_setImplementation(class_getInstanceMethod(knows, keep), keeps);
        }
        if (gives) {
            method_setImplementation(class_getInstanceMethod(knows, give), gives);
        }
        keeps = gives = NULL;
        note("driver not as expected", CGRectZero);
        return YES;
    }
    SEL covering = NSSelectorFromString(@"coversMenuBarScreen");
    SEL presenting = NSSelectorFromString(@"updateFullscreenPresentation:");
    Method present = class_getInstanceMethod(knows, presenting);
    if (present && method_getNumberOfArguments(present) == 3) {
        shaped = NSSelectorFromString(@"isShaped");
        covers = in_place(game_window, covering, (IMP)covers_screen, "Bc", 2);
        presents = covers ? presenting : NULL;
    }
    const char *none = getenv("DECK16_NO_POINTER");
    never = none && *none;
    SEL hide = NSSelectorFromString(@"hideCursor"), show = NSSelectorFromString(@"unhideCursor");
    SEL move = NSSelectorFromString(@"handleMouseMove:");
    // All three or none: half of it would hide a pointer nobody shows again.
    if (class_getInstanceMethod(knows, hide) && class_getInstanceMethod(knows, show) &&
        class_getInstanceMethod(knows, move)) {
        hides = in_place(knows, hide, (IMP)hide_it, "v", 2);
        shows = in_place(knows, show, (IMP)show_again, "v", 2);
        moves = in_place(knows, move, (IMP)mouse_moved, "v", 3);
        if (!hides || !shows || !moves) {
            if (hides) {
                method_setImplementation(class_getInstanceMethod(knows, hide), hides);
            }
            if (shows) {
                method_setImplementation(class_getInstanceMethod(knows, show), shows);
            }
            if (moves) {
                method_setImplementation(class_getInstanceMethod(knows, move), moves);
            }
            hides = shows = moves = NULL;
        }
    }
    if (moves) {
        // What the game asked for before this was loaded.
        Ivar wish = class_getInstanceVariable(knows, "clientWantsCursorHidden");
        const char *kind = wish ? ivar_getTypeEncoding(wish) : NULL;
        if (kind && (kind[0] == 'c' || kind[0] == 'B') && !kind[1]) {
            unwanted = *((BOOL *)((char *)(__bridge void *)driver + ivar_getOffset(wish)));
        }
        at_rest = YES;
        Ivar place = class_getInstanceVariable(knows, "forceNextMouseMoveAbsolute");
        kind = place ? ivar_getTypeEncoding(place) : NULL;
        if (kind && (kind[0] == 'c' || kind[0] == 'B') && !kind[1]) {
            as_place = place;
        }
    }
    // The window comes, goes, is laid elsewhere or made larger; the game
    // comes to the front; a screen is plugged in or pulled out.
    NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
    for (NSNotificationName change in @[
             NSWindowDidBecomeKeyNotification, NSWindowDidResizeNotification,
             NSWindowDidMoveNotification, NSWindowDidChangeScreenNotification,
             NSApplicationDidBecomeActiveNotification,
             NSApplicationDidChangeScreenParametersNotification
         ]) {
        // A window or the game that comes to the front does so below a
        // pointer that macOS counts as another program's.
        BOOL comes = change == NSWindowDidBecomeKeyNotification ||
                     change == NSApplicationDidBecomeActiveNotification;
        [center addObserverForName:change
                            object:nil
                             queue:[NSOperationQueue mainQueue]
                        usingBlock:^(NSNotification *unused) {
                          (void)unused;
                          at_rest = at_rest || (comes && moves);
                          settle();
                        }];
    }
    // Leaving: the pointer belongs to whatever comes to the front. The area
    // is not touched here, Wine and macOS let go of it by themselves.
    for (NSNotificationName leave in
         @[ NSApplicationDidResignActiveNotification, NSWindowDidResignKeyNotification ]) {
        [center addObserverForName:leave
                            object:nil
                             queue:[NSOperationQueue mainQueue]
                        usingBlock:^(NSNotification *unused) {
                          (void)unused;
                          cover();
                        }];
    }
    note("begun", CGRectZero);
    settle();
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
