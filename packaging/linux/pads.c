// SPDX-License-Identifier: GPL-3.0-only
//
// What Unreal Tournament and Unreal Tournament 2004 lack for a controller on
// Linux. Deck16 loads this before the games it starts while one is plugged in.
// packaging/mac/pads.m does the same on a Mac, and says more about the why.
//
// They ask SDL for a plain joystick: buttons and axes in the order in which
// the driver of the system happens to have them, another one for every maker,
// the triggers as axes the games cannot fire with and the cross as something
// they never ask for. SDL knows better: what lies where on hundreds of
// controllers. So here every one of them becomes the same joystick, with
// sixteen buttons and six axes in the order crates/core/src/classic.rs has.
//
// A stick is a mouse to them: held still, it turns the faster the more
// pictures a second there are. So what it says is made smaller for every
// picture that takes less than a sixtieth of a second, and it gets a place
// to rest and finer ways near the middle.
//
// And their menus are for mouse and keyboard only. While one is open, a stick
// moves the pointer, the lower button clicks and the right one goes back.

#define _GNU_SOURCE
#include <dlfcn.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>
#include "splash.h"

// How far a stick has to go to count, and how fast the pointer is then, in
// heights of the window a second.
static const float DEAD = 0.15f;
// The same for looking and walking.
static const double REST = 0.1;
static const float FASTEST = 1.1f;
// The pointer Unreal Tournament 2004 draws goes further for the same way.
static const float OWN = 0.5f;
// From here on a trigger is pressed.
static const int PRESSED = 12000;

// One of the games has the second SDL, the other the third. Neither comes
// with Deck16, so what is needed of them is found by name and written down
// here as their headers have it.
enum { KEY_DOWN = 0x300, KEY_UP, MOTION = 0x400, BUTTON_DOWN, BUTTON_UP };
enum { LEFT_BUTTON = 1, ESCAPE_PLACE = 41, ESCAPE = 27 };
enum { CONTROLLERS = 0x2000 };
// What SDL calls the buttons and the sticks, the same in both.
enum { LOWER, RIGHT, SMALL_LEFT = 4, SMALL_RIGHT = 6 };
enum { LEFT_X, LEFT_Y, RIGHT_X, RIGHT_Y, LEFT_TRIGGER, RIGHT_TRIGGER };

// The order of `LINUX_BUTTONS` in crates/core/src/classic.rs. The triggers
// follow after these.
static const int BUTTONS[] = { 0, 1, 2, 3, SMALL_LEFT, SMALL_RIGHT, 7, 8, 9, 10, 11, 12, 13, 14 };
enum { PLAIN = sizeof BUTTONS / sizeof *BUTTONS, ALL = PLAIN + 2, AXES = 6 };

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
    bool looked, third, whole;
    void *library;
    void *(*open)(uint32_t);
    void (*update)(void);
    int16_t (*axis)(void *, int);
    uint8_t (*button)(void *, int);
    int (*axes)(void *), (*buttons)(void *), (*hats)(void *), (*balls)(void *);
    int (*start)(uint32_t);
    // The same by what lies where.
    void *(*open_pad)(uint32_t);
    bool (*is_pad)(uint32_t);
    int16_t (*pad_axis)(void *, int);
    uint8_t (*pad_button)(void *, int);
    int (*number2)(void);
    uint32_t *(*all3)(int *);
    void (*let_go)(void *);
    // For the pointer.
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

// What the game opened, and the same controller as SDL knows it.
static void *stick, *pad;

static void find_sdl(bool third) {
    if (sdl.looked) return;
    sdl.looked = true;
    sdl.third = third;
    // Loaded by the game already; this only asks for it.
    sdl.library = dlopen(third ? "libSDL3.so.0" : "libSDL2-2.0.so.0", RTLD_NOW | RTLD_NOLOAD);
#define FIND(field, name) \
    if (!(*(void **)&sdl.field = sdl.library ? dlsym(sdl.library, name) : dlsym(RTLD_NEXT, name))) missing = true
    bool missing = false;
    FIND(open, third ? "SDL_OpenJoystick" : "SDL_JoystickOpen");
    FIND(update, third ? "SDL_UpdateJoysticks" : "SDL_JoystickUpdate");
    FIND(axis, third ? "SDL_GetJoystickAxis" : "SDL_JoystickGetAxis");
    FIND(button, third ? "SDL_GetJoystickButton" : "SDL_JoystickGetButton");
    FIND(axes, third ? "SDL_GetNumJoystickAxes" : "SDL_JoystickNumAxes");
    FIND(buttons, third ? "SDL_GetNumJoystickButtons" : "SDL_JoystickNumButtons");
    FIND(hats, third ? "SDL_GetNumJoystickHats" : "SDL_JoystickNumHats");
    FIND(balls, third ? "SDL_GetNumJoystickBalls" : "SDL_JoystickNumBalls");
    if (missing) {
        // Without these a game would get no answer at all.
        fprintf(stderr, "deck16: SDL is not the one this was made for\n");
        abort();
    }
    FIND(start, "SDL_InitSubSystem");
    FIND(open_pad, third ? "SDL_OpenGamepad" : "SDL_GameControllerOpen");
    FIND(is_pad, third ? "SDL_IsGamepad" : "SDL_IsGameController");
    FIND(pad_axis, third ? "SDL_GetGamepadAxis" : "SDL_GameControllerGetAxis");
    FIND(pad_button, third ? "SDL_GetGamepadButton" : "SDL_GameControllerGetButton");
    if (third) {
        FIND(all3, "SDL_GetJoysticks");
        FIND(let_go, "SDL_free");
        FIND(held3, "SDL_GetWindowRelativeMouseMode");
        FIND(where3, "SDL_GetMouseState");
        FIND(move3, "SDL_WarpMouseInWindow");
    } else {
        FIND(number2, "SDL_NumJoysticks");
        FIND(held2, "SDL_GetRelativeMouseMode");
        FIND(where2, "SDL_GetMouseState");
        FIND(move2, "SDL_WarpMouseInWindow");
    }
    FIND(focus, "SDL_GetKeyboardFocus");
    FIND(number, "SDL_GetWindowID");
    FIND(size, "SDL_GetWindowSize");
    FIND(push, "SDL_PushEvent");
#undef FIND
    sdl.whole = !missing;
}

// The controller the game asks for, or the first one there is if that is
// something else: some keyboards and mice count as joysticks too.
static void *open_any(uint32_t asked, bool third) {
    find_sdl(third);
    if (!sdl.whole) return sdl.open(asked);
    // By where the buttons lie, not by what is printed on them.
    setenv("SDL_GAMECONTROLLER_USE_BUTTON_LABELS", "0", 0);
    sdl.start(CONTROLLERS);
    uint32_t wanted = asked;
    if (!sdl.is_pad(asked)) {
        int count = 0;
        uint32_t *all = third ? sdl.all3(&count) : NULL;
        if (!third) count = sdl.number2();
        for (int at = 0; at < count; at++) {
            uint32_t one = all ? all[at] : (uint32_t)at;
            if (sdl.is_pad(one)) {
                wanted = one;
                break;
            }
        }
        if (all) sdl.let_go(all);
    }
    void *opened = sdl.open(wanted);
    void *known = opened && sdl.is_pad(wanted) ? sdl.open_pad(wanted) : NULL;
    if (known) {
        stick = opened;
        pad = known;
    }
    return opened;
}

static double now(void) {
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    return time.tv_sec + time.tv_nsec / 1e9;
}

static bool menu_open;

// The sticks are the axes 0, 1, 3 and 4. The other two were the triggers.
static int16_t steadied(int asked) {
    static const int AXIS[AXES] = { LEFT_X, LEFT_Y, -1, RIGHT_X, RIGHT_Y, -1 };
    static double before[AXES], left_over[AXES];
    if (asked < 0 || asked >= AXES || AXIS[asked] < 0) return 0;
    double said = sdl.pad_axis(pad, AXIS[asked]);
    // On a Mac up is more, and that is what classic.rs counts on.
    if (asked == 1 || asked == 4) said = -said;
    double time = now();
    double passed = fmax(0, fmin(1.0 / 60.0, time - before[asked]));
    before[asked] = time;
    if (menu_open) return 0;
    double far = fmin(1, fabs(said / 32767.0));
    if (far < REST) {
        left_over[asked] = 0;
        return 0;
    }
    far = (far - REST) / (1 - REST);
    if (asked > 2) far = pow(far, 1.7);
    double wanted = copysign(far * 32767, said) * passed * 60 + left_over[asked];
    double whole = fmax(-32767, fmin(32767, trunc(wanted)));
    left_over[asked] = wanted - whole;
    return (int16_t)whole;
}

static uint8_t pressed(int asked) {
    // What is pressed in a menu is for the pointer, see below. Only the small
    // buttons go on to the game: they open and close it.
    if (asked < 0 || asked >= ALL) return 0;
    if (asked >= PLAIN) {
        return !menu_open && sdl.pad_axis(pad, LEFT_TRIGGER + asked - PLAIN) > PRESSED;
    }
    int button = BUTTONS[asked];
    if (menu_open && button != SMALL_LEFT && button != SMALL_RIGHT) return 0;
    return sdl.pad_button(pad, button);
}

// Unreal Tournament 2004 holds the mouse in its menus as well and draws a
// pointer of its own. Whether a menu is open it notes for itself, in its
// client, which its engine knows. The places are those of the version
// OldUnreal has released. They are read with care, so another version costs
// no more than the pointer.
static bool read_safely(uintptr_t from, void *to, size_t size) {
    struct iovec here = { to, size }, there = { (void *)from, size };
    return from && process_vm_readv(getpid(), &here, 1, &there, 1, 0) == (ssize_t)size;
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

// The place of the pointer, kept here in parts of a point.
static float at_x, at_y;

static void push_motion(uint32_t window, float x, float y) {
    union { Motion3 three; uint8_t room[128]; } event;
    memset(&event, 0, sizeof event);
    event.three = (Motion3){ .type = MOTION, .window = window, .way_x = x, .way_y = y };
    sdl.push(&event);
}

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

static float past_dead(int axis) {
    float way = sdl.pad_axis(pad, axis) / 32767.0f, far = fabsf(way);
    if (far < DEAD) return 0;
    far = (far - DEAD) / (1 - DEAD);
    // Slow near the middle, for small buttons.
    return copysignf(fminf(1, far * far), way);
}

static void in_menu(void) {
    static double before;
    static bool clicked, went_back, last_click, last_back;
    double time = now();
    float passed = fminf((float)(time - before), 0.05f);
    before = time;
    void *window = sdl.focus();
    // In the game the mouse is held and only its ways count.
    bool held = window && (sdl.third ? sdl.held3(window) : sdl.held2());
    bool own = held && own_pointer();
    bool menu = window && (!held || own);
    menu_open = menu;
    uint32_t number = window ? sdl.number(window) : 0;
    float x = fmaxf(-1, fminf(1, past_dead(LEFT_X) + past_dead(RIGHT_X)));
    float y = fmaxf(-1, fminf(1, past_dead(LEFT_Y) + past_dead(RIGHT_Y)));
    bool click = sdl.pad_button(pad, LOWER), back = sdl.pad_button(pad, RIGHT);
    int width = 0, height = 0;
    if (menu && (x != 0 || y != 0)) sdl.size(window, &width, &height);
    if (own && height) {
        float way = OWN * FASTEST * height * passed;
        push_motion(number, x * way, y * way);
    } else if (height) {
        float there_x = 0, there_y = 0;
        if (sdl.third) {
            sdl.where3(&there_x, &there_y);
        } else {
            int whole_x = 0, whole_y = 0;
            sdl.where2(&whole_x, &whole_y);
            there_x = whole_x;
            there_y = whole_y;
        }
        // The mouse may have moved it meanwhile.
        if (fabsf(there_x - at_x) > 1.5f || fabsf(there_y - at_y) > 1.5f) {
            at_x = there_x;
            at_y = there_y;
        }
        at_x = fmaxf(0, fminf(width - 1, at_x + x * FASTEST * height * passed));
        at_y = fmaxf(0, fminf(height - 1, at_y + y * FASTEST * height * passed));
        if (sdl.third) {
            sdl.move3(window, at_x, at_y);
        } else {
            sdl.move2(window, (int)at_x, (int)at_y);
        }
    }
    // Only what is pressed while a menu is open, and always let go again.
    if (menu && click && !last_click) {
        push_button(number, true);
        clicked = true;
    } else if (clicked && !click) {
        push_button(number, false);
        clicked = false;
    }
    if (menu && back && !last_back) {
        push_escape(number, true);
        went_back = true;
    } else if (went_back && !back) {
        push_escape(number, false);
        went_back = false;
    }
    last_click = click;
    last_back = back;
#ifdef DECK16_TEST
    static int count;
    if (count++ % 60 == 0)
        fprintf(stderr, "menu %d own %d held %d at %.0f %.0f stick %.2f %.2f %d %d\n", menu, own, held,
            at_x, at_y, x, y, click, back);
#endif
}

static void update(bool third) {
    find_sdl(third);
    sdl.update();
    if (pad) in_menu();
}

#define OURS __attribute__((visibility("default")))
// Unreal Tournament.
OURS void *SDL_JoystickOpen(int asked) { return open_any((uint32_t)asked, false); }
OURS void SDL_JoystickUpdate(void) { update(false); }
OURS int SDL_JoystickNumAxes(void *of) { find_sdl(false); return pad && of == stick ? AXES : sdl.axes(of); }
OURS int SDL_JoystickNumButtons(void *of) { find_sdl(false); return pad && of == stick ? ALL : sdl.buttons(of); }
OURS int SDL_JoystickNumHats(void *of) { find_sdl(false); return pad && of == stick ? 0 : sdl.hats(of); }
OURS int SDL_JoystickNumBalls(void *of) { find_sdl(false); return pad && of == stick ? 0 : sdl.balls(of); }
OURS int16_t SDL_JoystickGetAxis(void *of, int axis) {
    find_sdl(false);
    return pad && of == stick ? steadied(axis) : sdl.axis(of, axis);
}
OURS uint8_t SDL_JoystickGetButton(void *of, int button) {
    find_sdl(false);
    return pad && of == stick ? pressed(button) : sdl.button(of, button);
}
// Unreal Tournament 2004.
OURS void *SDL_OpenJoystick(uint32_t asked) { return open_any(asked, true); }
OURS void SDL_UpdateJoysticks(void) { update(true); }
OURS int SDL_GetNumJoystickAxes(void *of) { find_sdl(true); return pad && of == stick ? AXES : sdl.axes(of); }
OURS int SDL_GetNumJoystickButtons(void *of) { find_sdl(true); return pad && of == stick ? ALL : sdl.buttons(of); }
OURS int SDL_GetNumJoystickHats(void *of) { find_sdl(true); return pad && of == stick ? 0 : sdl.hats(of); }
OURS int SDL_GetNumJoystickBalls(void *of) { find_sdl(true); return pad && of == stick ? 0 : sdl.balls(of); }
OURS int16_t SDL_GetJoystickAxis(void *of, int axis) {
    find_sdl(true);
    return pad && of == stick ? steadied(axis) : sdl.axis(of, axis);
}
OURS bool SDL_GetJoystickButton(void *of, int button) {
    find_sdl(true);
    return pad && of == stick ? pressed(button) : sdl.button(of, button) != 0;
}
