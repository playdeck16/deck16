// SPDX-License-Identifier: GPL-3.0-only
//
// What Unreal Tournament and Unreal Tournament 2004 lack for a controller on
// a Mac. Deck16 loads this into the copies it starts, see
// crates/core/src/early_pads.rs.
//
// They look for controllers once, when they start, and take what is there at
// that moment. macOS names the connected controllers a moment after a program
// has asked for the first time, and only to one that lets its run loop turn,
// which these games do later. So they find none. This asks first, before the
// game begins, and waits for the answer: about 20 ms.
//
// And their menus are for mouse and keyboard only. While one is open, a stick
// moves the pointer, the lower button clicks and the right one goes back. In
// the game itself nothing is added.
//
// They also take a stick for a mouse: what it says is a way gone since the
// last picture. Held still, it turns the faster the more pictures a second
// there are, and on a Mac there are many hundred. So what a stick says is
// made smaller here for every picture that takes less than a sixtieth of a
// second. And it gets a place to rest and finer ways near the middle.
//
// And those built on the second SDL open on the main screen whatever they are
// told. Deck16 says where the screen lies that it is on, and their window is
// made there and is there when it becomes a full screen.
//
// And the pointer. Unreal and Unreal Tournament take the mouse for themselves
// in a fight and give it back in their menus, also where they fill a screen.
// With a second screen beside that one the pointer walked over there from a
// menu, into whatever the user has laid on its corners, and a click there
// took the keyboard from the game. A window that fills its screen keeps the
// pointer inside while the game asks for nothing, as a game in full screen
// does on Windows. macOS itself keeps it there, so it is not out for a moment
// either, and only for the program in front: with Command and Tab, or any
// other change of program, it is free at once. Deck16 asks for this by name,
// for the games that need it; packaging/mac/hold.m does it for those that
// run with Wine.
//
// And a recording in Unreal Tournament 2004. Told at its start to show one,
// it loads the map in the moment its window has opened, and in about every
// third start through Deck16 that window stayed black to the end, with the
// game drawing on behind it. Asked while a match was running, it showed the
// recording in ten starts of ten; that is also how its own menu asks. So
// Deck16 names the recording here, and the game is asked once its picture
// has stood for a while. Nothing of this happens in a start without one.

#import <AppKit/AppKit.h>
#import <GameController/GameController.h>
#import <dlfcn.h>
#import <mach/mach.h>
#import <mach/mach_vm.h>
#import <objc/runtime.h>

// Deck16 only loads this when it sees a controller. One that is switched off
// at the wrong moment must not hold the game.
static const CFTimeInterval LONGEST = 1.5;
static const CFTimeInterval EVERY = 1.0 / 120.0;
// How far a stick has to go to count, and how fast the pointer is then, in
// heights of the window a second.
static const float DEAD = 0.15f;
// The same for looking and walking.
static const double REST = 0.1;
static const float FASTEST = 1.1f;
// The pointer Unreal Tournament 2004 draws goes further for the same way.
static const float OWN = 0.5f;

// One of the games has the second SDL, the other the third. Neither comes
// with Deck16, so what is needed of them is found by name and written down
// here as their headers have it.
enum { KEY_DOWN = 0x300, KEY_UP, MOTION = 0x400, BUTTON_DOWN, BUTTON_UP };
enum { LEFT_BUTTON = 1, ESCAPE_PLACE = 41, ESCAPE = 27 };

typedef struct {
    uint32_t type, timestamp, window, which;
    uint8_t button, state, clicks, unused;
    int32_t x, y;
} Button2;
typedef struct {
    uint32_t type, unused;
    uint64_t timestamp;
    uint32_t window, which;
    uint8_t button, down, clicks, padding;
    float x, y;
} Button3;
typedef struct {
    uint32_t type, unused;
    uint64_t timestamp;
    uint32_t window, which, buttons;
    float x, y, way_x, way_y;
} Motion3;
typedef struct {
    uint32_t type, timestamp, window;
    uint8_t state, repeat, unused[2];
    int32_t place, key;
    uint16_t modifiers;
    uint32_t more;
} Key2;
typedef struct {
    uint32_t type, unused;
    uint64_t timestamp;
    uint32_t window, which;
    int32_t place;
    uint32_t key;
    uint16_t modifiers, raw;
    uint8_t down, repeat;
} Key3;

static struct {
    bool looked, third;
    void *(*focus)(void);
    uint32_t (*number)(void *);
    int (*size)(void *, int *, int *);
    int (*push)(void *);
    int (*held2)(void);
    bool (*held3)(void *);
    uint32_t (*where2)(int *, int *);
    uint32_t (*where3)(float *, float *);
    void (*move2)(void *, int, int);
    void (*move3)(void *, float, float);
} sdl;

static bool find_sdl(void) {
    if (!sdl.looked) {
        sdl.looked = true;
#define FIND(field, name) *(void **)&sdl.field = dlsym(RTLD_DEFAULT, name)
        FIND(focus, "SDL_GetKeyboardFocus");
        FIND(number, "SDL_GetWindowID");
        FIND(size, "SDL_GetWindowSize");
        FIND(push, "SDL_PushEvent");
        FIND(held3, "SDL_GetWindowRelativeMouseMode");
        sdl.third = sdl.held3 != NULL;
        if (sdl.third) {
            FIND(where3, "SDL_GetMouseState");
            FIND(move3, "SDL_WarpMouseInWindow");
        } else {
            FIND(held2, "SDL_GetRelativeMouseMode");
            FIND(where2, "SDL_GetMouseState");
            FIND(move2, "SDL_WarpMouseInWindow");
        }
#undef FIND
    }
    return sdl.focus && sdl.number && sdl.size && sdl.push
        && (sdl.third ? sdl.where3 && sdl.move3 : sdl.held2 && sdl.where2 && sdl.move2);
}

// Unreal Tournament 2004 holds the mouse in its menus as well and draws a
// pointer of its own. Whether a menu is open it notes for itself, to draw
// fewer pictures a second then: in its client, which its engine knows. The
// places are those of the version OldUnreal has released. They are read with
// care, so another version costs no more than the pointer.
static bool read_safely(uintptr_t from, void *to, size_t size) {
    mach_vm_size_t got = 0;
    return from && mach_vm_read_overwrite(mach_task_self(), from, size,
        (mach_vm_address_t)to, &got) == KERN_SUCCESS && got == size;
}

static bool own_pointer(void) {
    static uintptr_t engine_at;
    static bool looked;
    if (!looked) {
        looked = true;
        engine_at = (uintptr_t)dlsym(RTLD_DEFAULT, "_ZN7UEngine7GEngineE");
    }
    uintptr_t engine = 0, client = 0;
    int32_t open = 0;
    return sdl.third && read_safely(engine_at, &engine, sizeof engine) && engine
        && read_safely(engine + 0x60, &client, sizeof client) && client
        && read_safely(client + 0x94, &open, sizeof open) && open == 1;
}

// That pointer follows the ways of the mouse.
static void push_motion(uint32_t window, float x, float y) {
    union { Motion3 three; uint8_t room[128]; } event;
    memset(&event, 0, sizeof event);
    event.three = (Motion3){ .type = MOTION, .window = window,
        .way_x = x, .way_y = y };
    sdl.push(&event);
}

static bool menu_open;

// The two sticks are the axes 0, 1, 3 and 4, see crates/core/src/classic.rs.
static int16_t steadied(int axis, int16_t said) {
    static double before[8], left_over[8];
    if (axis < 0 || axis > 7 || axis == 2 || axis == 5) {
        return said;
    }
    double now = CFAbsoluteTimeGetCurrent();
    double passed = fmax(0, fmin(1.0 / 60.0, now - before[axis]));
    before[axis] = now;
    if (menu_open) {
        return 0;
    }
    double far = fmin(1, fabs(said / 32767.0));
    if (far < REST) {
        left_over[axis] = 0;
        return 0;
    }
    far = (far - REST) / (1 - REST);
    if (axis > 2) {
        far = pow(far, 1.7);
    }
    double wanted = copysign(far * 32767, said) * passed * 60 + left_over[axis];
    double whole = fmax(-32767, fmin(32767, trunc(wanted)));
    left_over[axis] = wanted - whole;
    return (int16_t)whole;
}

extern int16_t SDL_JoystickGetAxis(void *stick, int axis) __attribute__((weak_import));
extern int16_t SDL_GetJoystickAxis(void *stick, int axis) __attribute__((weak_import));

// Deck16 says which two buttons change places: the games do nothing with
// those after the sixteenth.
static int changed[2] = { -1, -1 };

static int button_for(int asked) {
    return asked == changed[0] ? changed[1] : asked == changed[1] ? changed[0] : asked;
}

extern uint8_t SDL_JoystickGetButton(void *stick, int button) __attribute__((weak_import));
extern bool SDL_GetJoystickButton(void *stick, int button) __attribute__((weak_import));

static uint8_t button2(void *stick, int button) {
    return SDL_JoystickGetButton(stick, button_for(button));
}

static bool button3(void *stick, int button) {
    return SDL_GetJoystickButton(stick, button_for(button));
}

#ifdef DECK16_TEST
// "axis value" in this file is what the stick says.
static int16_t made_up(int axis, int16_t said) {
    FILE *file = fopen(getenv("DECK16_TEST_STICK") ?: "", "r");
    int which = 0, value = 0;
    if (file) {
        said = fscanf(file, "%d %d", &which, &value) == 2 && which == axis ? (int16_t)value : 0;
        fclose(file);
    }
    return said;
}
#else
#define made_up(axis, said) (said)
#endif

static int16_t axis2(void *stick, int axis) {
    return steadied(axis, made_up(axis, SDL_JoystickGetAxis(stick, axis)));
}

static int16_t axis3(void *stick, int axis) {
    return steadied(axis, made_up(axis, SDL_GetJoystickAxis(stick, axis)));
}

// The screen to open on, in points from the upper left corner of the main
// one. The third SDL has the same names, but a window is made without a place
// there and moved afterwards.
static struct {
    int left, top, width, height;
} area;

extern void *SDL_CreateWindow(const char *title, uint64_t a, uint64_t b, uint64_t c, uint64_t d,
    uint64_t e) __attribute__((weak_import));
extern int SDL_SetWindowFullscreen(void *window, uint32_t how) __attribute__((weak_import));

static void to_screen(void *window) {
    void (*move)(void *, int, int) = (void (*)(void *, int, int))dlsym(RTLD_DEFAULT, "SDL_SetWindowPosition");
    int width = 0, height = 0;
    sdl.size(window, &width, &height);
    if (move) {
        move(window, area.left + (area.width - width) / 2, area.top + (area.height - height) / 2);
    }
}

static void *create_window(const char *title, uint64_t a, uint64_t b, uint64_t c, uint64_t d,
    uint64_t e) {
    if (area.width && find_sdl() && !sdl.third) {
        a = (uint32_t)(area.left + (area.width - (int)c) / 2);
        b = (uint32_t)(area.top + (area.height - (int)d) / 2);
    }
    void *window = SDL_CreateWindow(title, a, b, c, d, e);
    if (window && area.width && find_sdl() && sdl.third) {
        to_screen(window);
    }
    return window;
}

static int set_fullscreen(void *window, uint32_t how) {
    if (how && area.width && find_sdl() && !sdl.third) {
        to_screen(window);
    }
    return SDL_SetWindowFullscreen(window, how);
}

// Unreal Tournament makes the larger ones of its texts from the fonts of the
// system, in points of paper, and asks how many pixels an inch of the screen
// has. The screens it was made with had 96. A MacBook has 254, and there the
// head of the scoreboard lay across the names below it, two to three times
// as large as everything beside it. Deck16 says how many it is to count on.
extern int SDL_GetDisplayDPI(int display, float *across, float *wide, float *high) __attribute__((weak_import));

static int display_dpi(int display, float *across, float *wide, float *high) {
    const char *told = getenv("DECK16_INCH");
    float inch = told ? strtof(told, NULL) : 0;
    if (inch < 48 || inch > 600) {
        return SDL_GetDisplayDPI(display, across, wide, high);
    }
    if (across) *across = inch;
    if (wide) *wide = inch;
    if (high) *high = inch;
    return 0;
}

__attribute__((used, section("__DATA,__interpose"))) static const struct {
    const void *with, *instead_of;
} exchanges[] = {
    { (const void *)display_dpi, (const void *)SDL_GetDisplayDPI },
    { (const void *)axis2, (const void *)SDL_JoystickGetAxis },
    { (const void *)axis3, (const void *)SDL_GetJoystickAxis },
    { (const void *)button2, (const void *)SDL_JoystickGetButton },
    { (const void *)button3, (const void *)SDL_GetJoystickButton },
    { (const void *)create_window, (const void *)SDL_CreateWindow },
    { (const void *)set_fullscreen, (const void *)SDL_SetWindowFullscreen },
};

// The place of the pointer, kept here in parts of a point.
static float at_x, at_y;

static void push_button(uint32_t window, bool down) {
    union { Button2 two; Button3 three; uint8_t room[128]; } event;
    memset(&event, 0, sizeof event);
    if (sdl.third) {
        event.three = (Button3){ .type = down ? BUTTON_DOWN : BUTTON_UP, .window = window,
            .button = LEFT_BUTTON, .down = down, .clicks = 1, .x = at_x, .y = at_y };
    } else {
        event.two = (Button2){ .type = down ? BUTTON_DOWN : BUTTON_UP, .window = window,
            .button = LEFT_BUTTON, .state = down, .clicks = 1, .x = (int)at_x, .y = (int)at_y };
    }
    sdl.push(&event);
}

static void push_escape(uint32_t window, bool down) {
    union { Key2 two; Key3 three; uint8_t room[128]; } event;
    memset(&event, 0, sizeof event);
    if (sdl.third) {
        event.three = (Key3){ .type = down ? KEY_DOWN : KEY_UP, .window = window,
            .place = ESCAPE_PLACE, .key = ESCAPE, .down = down };
    } else {
        event.two = (Key2){ .type = down ? KEY_DOWN : KEY_UP, .window = window,
            .state = down, .place = ESCAPE_PLACE, .key = ESCAPE };
    }
    sdl.push(&event);
}

typedef struct {
    float x, y;
    bool click, back;
} Hand;

static float past_dead(float way) {
    float far = fabsf(way);
    if (far < DEAD) {
        return 0;
    }
    far = (far - DEAD) / (1 - DEAD);
    // Slow near the middle, for small buttons.
    return copysignf(far * far, way);
}

static Hand read_hand(void) {
    Hand hand = { 0 };
#ifdef DECK16_TEST
    // For trying it without a hand: "x y click back" in this file.
    FILE *file = fopen(getenv("DECK16_TEST_HAND") ?: "", "r");
    if (file) {
        int click = 0, back = 0;
        if (fscanf(file, "%f %f %d %d", &hand.x, &hand.y, &click, &back) == 4) {
            hand.click = click;
            hand.back = back;
        }
        fclose(file);
        return hand;
    }
#endif
    for (GCController *controller in GCController.controllers) {
        GCExtendedGamepad *pad = controller.extendedGamepad;
        if (!pad) {
            continue;
        }
        hand.x += past_dead(pad.leftThumbstick.xAxis.value) + past_dead(pad.rightThumbstick.xAxis.value);
        hand.y -= past_dead(pad.leftThumbstick.yAxis.value) + past_dead(pad.rightThumbstick.yAxis.value);
        // Named by what is printed on them, see crates/core/src/classic.rs.
        bool other = [controller.productCategory isEqualToString:@"Switch Pro Controller"]
            || [controller.productCategory isEqualToString:@"Nintendo Switch Joy-Con (L/R)"];
        bool a = pad.buttonA.isPressed, b = pad.buttonB.isPressed;
        hand.click |= other ? b : a;
        hand.back |= other ? a : b;
    }
    hand.x = fmaxf(-1, fminf(1, hand.x));
    hand.y = fmaxf(-1, fminf(1, hand.y));
    return hand;
}

static void in_menu(CFRunLoopTimerRef timer, void *info) {
    (void)timer;
    (void)info;
    static CFAbsoluteTime before;
    static Hand last;
    static bool clicked, went_back;
    if (!find_sdl()) {
        return;
    }
    CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
    float passed = fminf((float)(now - before), 0.05f);
    before = now;
    @autoreleasepool {
        Hand hand = read_hand();
        void *window = sdl.focus();
        // In the game the mouse is held and only its ways count.
        bool held = window && (sdl.third ? sdl.held3(window) : sdl.held2());
        bool own = held && own_pointer();
        bool menu = window && (!held || own);
        menu_open = menu;
        uint32_t number = window ? sdl.number(window) : 0;
        int width = 0, height = 0;
        if (menu && (hand.x != 0 || hand.y != 0)) {
            sdl.size(window, &width, &height);
        }
        if (own && height) {
            float way = OWN * FASTEST * height * passed;
            push_motion(number, hand.x * way, hand.y * way);
        } else if (height) {
            float x = 0, y = 0;
            if (sdl.third) {
                sdl.where3(&x, &y);
            } else {
                int there_x = 0, there_y = 0;
                sdl.where2(&there_x, &there_y);
                x = there_x;
                y = there_y;
            }
            // The mouse may have moved it meanwhile.
            if (fabsf(x - at_x) > 1.5f || fabsf(y - at_y) > 1.5f) {
                at_x = x;
                at_y = y;
            }
            at_x = fmaxf(0, fminf(width - 1, at_x + hand.x * FASTEST * height * passed));
            at_y = fmaxf(0, fminf(height - 1, at_y + hand.y * FASTEST * height * passed));
            if (sdl.third) {
                sdl.move3(window, at_x, at_y);
            } else {
                sdl.move2(window, (int)at_x, (int)at_y);
            }
        }
        // Only what is pressed while a menu is open, and always let go again.
        if (menu && hand.click && !last.click) {
            push_button(number, true);
            clicked = true;
        } else if (clicked && !hand.click) {
            push_button(number, false);
            clicked = false;
        }
        if (menu && hand.back && !last.back) {
            push_escape(number, true);
            went_back = true;
        } else if (went_back && !hand.back) {
            push_escape(number, false);
            went_back = false;
        }
        last = hand;
#ifdef DECK16_TEST
        static int count;
        if (count++ % 120 == 0) {
            fprintf(stderr, "menu %d own %d window %u at %.0f %.0f hand %.2f %.2f %d %d\n", menu, own, number,
                at_x, at_y, hand.x, hand.y, hand.click, hand.back);
        }
#endif
    }
}

// How much of its screen a window has to cover to count as filling it: the
// strip beside the camera of a MacBook stays free above a game.
static const CGFloat FILLS[2] = { 0.98, 0.93 };
// How far from the edges of the window the pointer stays. At the last row of
// a screen the Dock comes out of hiding, also over a game.
static const CGFloat WALL = 1;

// How macOS is asked to keep the pointer in a part of a window, and what it
// did for that before this was loaded.
static SEL confine;
static IMP confined;
// What the game itself last asked for, kept with its window.
static const char ASKED;
// For looking at what happened: every change, if a file is named for it.
static FILE *notes;

static void note(const char *what, NSRect area) {
    static const char *noted;
    static NSRect noted_area;
    if (!notes || (what == noted && NSEqualRects(area, noted_area))) {
        return;
    }
    noted = what;
    noted_area = area;
    fprintf(notes, "%.3f %d %s %.0f,%.0f %.0fx%.0f\n", NSProcessInfo.processInfo.systemUptime,
        (int)getpid(), what, area.origin.x, area.origin.y, area.size.width, area.size.height);
    fflush(notes);
}

// Whether a window fills its screen the way a game in full screen does: in a
// space of its own, or over the whole screen without a title bar. A window
// made as large as it goes has one.
static BOOL fills(NSWindow *window) {
    NSScreen *screen = window.screen;
    if (!screen || !window.visible) {
        return NO;
    }
    if (window.styleMask & NSWindowStyleMaskFullScreen) {
        return YES;
    }
    if (window.styleMask & NSWindowStyleMaskTitled) {
        return NO;
    }
    NSSize has = window.frame.size, whole = screen.frame.size;
    return has.width >= whole.width * FILLS[0] && has.height >= whole.height * FILLS[1];
}

// Has macOS keep the pointer where it belongs for this window: where the
// game asked, and in all of the window if the game asked for nothing, the
// window fills its screen and there is another screen to get to.
static void keep(NSWindow *window) {
    if (!window) {
        return;
    }
    NSValue *asked = objc_getAssociatedObject(window, &ASKED);
    NSRect part = asked ? asked.rectValue : NSZeroRect;
    NSView *all = window.contentView;
    BOOL ours = NSIsEmptyRect(part) && all && NSScreen.screens.count >= 2 && fills(window);
    if (ours) {
        part = NSInsetRect(all.frame, WALL, WALL);
    }
    ((void (*)(id, SEL, NSRect))confined)(window, confine, part);
    note(ours ? "window" : NSIsEmptyRect(part) ? "free" : "asked", ours ? window.frame : part);
}

// Every such request of the game comes through here, so there is no moment
// in which the pointer of a window that fills its screen is free.
static void confine_to(NSWindow *self, SEL _cmd, NSRect part) {
    (void)_cmd;
    NSValue *asked = NSIsEmptyRect(part) ? nil : [NSValue valueWithRect:part];
    objc_setAssociatedObject(self, &ASKED, asked, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    keep(self);
}

// Nothing here looks at the pointer or moves it. It only chooses the area,
// whenever the game asks or its window changes. All of it or nothing: on a
// system that does not know the request as it is expected here, the game is
// as it was.
static void keep_pointer(void) {
    confine = NSSelectorFromString(@"setMouseConfinementRect:");
    Method method = class_getInstanceMethod([NSWindow class], confine);
    if (!method || method_getNumberOfArguments(method) != 3) {
        return;
    }
    char *back = method_copyReturnType(method), *takes = method_copyArgumentType(method, 2);
    BOOL fits = back && back[0] == 'v' && !back[1] && takes && !strncmp(takes, "{CGRect=", 8);
    free(back);
    free(takes);
    if (!fits) {
        return;
    }
    const char *file = getenv("DECK16_HOLD_NOTES");
    if (file && *file) {
        notes = fopen(file, "a");
    }
    confined = method_setImplementation(method, (IMP)confine_to);
    // The window gets the keyboard, goes into a space of its own or comes
    // out of it, is laid elsewhere or made larger; the game comes to the
    // front; a screen is plugged in or pulled out.
    for (NSNotificationName change in @[
            NSWindowDidBecomeKeyNotification, NSWindowDidResizeNotification,
            NSWindowDidMoveNotification, NSWindowDidChangeScreenNotification,
            NSWindowDidEnterFullScreenNotification, NSWindowDidExitFullScreenNotification,
            NSApplicationDidBecomeActiveNotification,
            NSApplicationDidChangeScreenParametersNotification ]) {
        [NSNotificationCenter.defaultCenter addObserverForName:change object:nil queue:nil
            usingBlock:^(NSNotification *unused) {
                (void)unused;
                if (NSThread.isMainThread) {
                    keep(NSApp.keyWindow);
                }
            }];
    }
    note("begun", NSZeroRect);
}

// How long the window of the game has to be there before it is asked for a
// recording, to show one or to make one, and how often that is looked at.
static const CFTimeInterval STANDS = 2.0;
static const CFTimeInterval LOOKS = 0.1;
// No command with the name of a recording is longer: the game keeps them in
// files.
enum { LONGEST_COMMAND = 270 };
// Whether the game is asked only once it says that it runs. Unreal does:
// its starter sets that word when it enters the loop it runs in, after its
// first map is there. Deck16 says which game waits for it.
static bool waits_for_loop;

// A recording begins with its map, and nothing else runs while that loads.
// After this it is there, and after as long once more so is its player.
static const CFTimeInterval PLAYS = 1.0;

// Unreal shows a recording from a place in the level where nobody stands,
// until somebody fires; then it looks through the eyes of the player. Here
// it does so by itself. The command is one of the player's own, not of the
// engine, and asked again it would go on to the next one: so only once.
static void look_through_player(CFRunLoopTimerRef timer, void *info) {
    (void)timer;
    if (!info) {
        CFRunLoopTimerContext again = {0, (void *)look_through_player, NULL, NULL, NULL};
        CFRunLoopTimerRef looks = CFRunLoopTimerCreate(
            NULL, CFAbsoluteTimeGetCurrent() + PLAYS, 0, 0, 0, look_through_player, &again);
        CFRunLoopAddTimer(CFRunLoopGetMain(), looks, kCFRunLoopCommonModes);
        CFRelease(looks);
        return;
    }
    uintptr_t player = 0, notes_of_game = 0;
    uintptr_t player_at = (uintptr_t)dlsym(RTLD_DEFAULT, "_ZN10ALevelInfo11LocalPlayerE");
    uintptr_t notes_at = (uintptr_t)dlsym(RTLD_DEFAULT, "GLog");
    int (*ask)(void *, const wchar_t *, void *) = (int (*)(void *, const wchar_t *, void *))dlsym(
        RTLD_DEFAULT, "_ZN7UPlayer4ExecEPKwR13FOutputDevice");
    if (!player_at || !notes_at || !ask
        || !read_safely(player_at, &player, sizeof player) || !player
        || !read_safely(notes_at, &notes_of_game, sizeof notes_of_game) || !notes_of_game) {
        return;
    }
    ask((void *)player, L"ViewPlayerNum", (void *)notes_of_game);
}

// The command the console of the game takes, given to its engine: both are
// found by name, as are the notes of the game, where an answer goes. Deck16
// offers this only for a game that has the names, see
// crates/core/src/early_pads.rs; without them the game is as it was.
static void ask_game(CFRunLoopTimerRef timer, void *info) {
    static CFAbsoluteTime since;
    const char *asked = info;
    BOOL stands = NO;
    @autoreleasepool {
        for (NSWindow *window in NSApp.windows) {
            // Not the strip macOS keeps above a full screen.
            stands |= window.visible && window.frame.size.height >= 200;
        }
    }
    CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
    if (!stands) {
        since = 0;
        return;
    }
    if (since == 0) {
        since = now;
    }
    if (now - since < STANDS) {
        return;
    }
    uintptr_t engine = 0, notes_of_game = 0;
    uintptr_t engine_at = (uintptr_t)dlsym(RTLD_DEFAULT, "_ZN7UEngine7GEngineE");
    uintptr_t notes_at = (uintptr_t)dlsym(RTLD_DEFAULT, "GLog");
    int (*ask)(void *, const wchar_t *, void *) = (int (*)(void *, const wchar_t *, void *))dlsym(
        RTLD_DEFAULT, "_ZN11UGameEngine4ExecEPKwR13FOutputDevice");
    if (!engine_at || !notes_at || !ask) {
        CFRunLoopTimerInvalidate(timer);
        return;
    }
    // The engine is made a moment after the window; then it is looked again.
    if (!read_safely(engine_at, &engine, sizeof engine) || !engine
        || !read_safely(notes_at, &notes_of_game, sizeof notes_of_game) || !notes_of_game) {
        return;
    }
    if (waits_for_loop) {
        int runs = 0;
        uintptr_t runs_at = (uintptr_t)dlsym(RTLD_DEFAULT, "GIsRunning");
        if (!runs_at) {
            CFRunLoopTimerInvalidate(timer);
            return;
        }
        // Still starting, or already leaving: then it is looked again.
        if (!read_safely(runs_at, &runs, sizeof runs) || !runs) {
            return;
        }
    }
    CFRunLoopTimerInvalidate(timer);
    // The game takes its commands in wide letters.
    wchar_t command[LONGEST_COMMAND + 1];
    size_t at = 0;
    for (const char *letter = asked; *letter && at < LONGEST_COMMAND; letter++) {
        command[at++] = (wchar_t)(unsigned char)*letter;
    }
    command[at] = 0;
    ask((void *)engine, command, (void *)notes_of_game);
    if (waits_for_loop && strncmp(asked, "demoplay ", 9) == 0) {
        CFRunLoopTimerRef looks = CFRunLoopTimerCreate(
            NULL, CFAbsoluteTimeGetCurrent() + PLAYS, 0, 0, 0, look_through_player, NULL);
        CFRunLoopAddTimer(CFRunLoopGetMain(), looks, kCFRunLoopCommonModes);
        CFRelease(looks);
    }
}

__attribute__((constructor)) static void begin(void) {
    // The game's own children have no use for it.
    unsetenv("DYLD_INSERT_LIBRARIES");
    const char *command = getenv("DECK16_DEMO");
    size_t letters = command ? strlen(command) : 0;
    if (letters > 0 && letters <= LONGEST_COMMAND) {
        waits_for_loop = getenv("DECK16_DEMO_LOOP") != NULL;
        CFRunLoopTimerContext given = { 0, strdup(command), NULL, NULL, NULL };
        CFRunLoopTimerRef looks = CFRunLoopTimerCreate(
            NULL, CFAbsoluteTimeGetCurrent() + LOOKS, LOOKS, 0, 0, ask_game, &given);
        CFRunLoopAddTimer(CFRunLoopGetMain(), looks, kCFRunLoopCommonModes);
    }
    const char *kept = getenv("DECK16_KEEP");
    if (kept && *kept) {
        keep_pointer();
    }
    const char *where = getenv("DECK16_AREA");
    if (where && sscanf(where, "%d %d %d %d", &area.left, &area.top, &area.width, &area.height) != 4) {
        area.width = 0;
    }
    // Only here for the screen: no controller to wait for.
    if (getenv("DECK16_NO_PAD")) {
        return;
    }
    const char *two = getenv("DECK16_BUTTONS");
    if (two && sscanf(two, "%d %d", &changed[0], &changed[1]) != 2) {
        changed[0] = changed[1] = -1;
    }
    @autoreleasepool {
        CFAbsoluteTime until = CFAbsoluteTimeGetCurrent() + LONGEST;
        while (GCController.controllers.count == 0 && CFAbsoluteTimeGetCurrent() < until) {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, true);
        }
    }
    CFRunLoopTimerRef timer = CFRunLoopTimerCreate(
        NULL, CFAbsoluteTimeGetCurrent() + 1, EVERY, 0, 0, in_menu, NULL);
    CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
}
