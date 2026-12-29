/* SPDX-License-Identifier: GPL-3.0-only
 *
 * For the Unreal Tournament of 2014 on a Mac: keeps its walls and floors
 * from turning into black grain under DXMT, and lets it draw half as many
 * pictures more where there is much to see.
 *
 * The game draws its world twice: first only how far everything is, then
 * the picture, of which it keeps a pixel only where it is as near as the
 * first time. For everything that does not move the two passes use two
 * vertex programs. They do the same sums in the same order, and on Windows
 * they give the same distance to the last digit. Under DXMT on Apple's
 * graphics they differ in that digit, a little more in places, and about
 * every second pixel of every wall and floor is thrown away.
 *
 * This file is built as a `d3d9.dll` and laid beside the game, which asks
 * that library for two functions only, both of them notes for a debugger.
 * Loaded that way it changes one thing in Direct3D 11: whatever is drawn
 * into a picture, and tested for being as near as what is there, is drawn
 * a few of the smallest steps of depth nearer. That is some thousandths of
 * a millimetre at arm's length and cannot be seen; the disagreement is
 * smaller still.
 *
 * The pictures: the game asks the graphics chip which things are hidden
 * behind others, and before each picture it waits for the answers to the
 * one before. Windows has them by then. Here it stood still for nearly half
 * of the time, asking again millions of times a second, and neither the
 * processor nor the graphics chip had enough to do. The game can also take
 * the answers of the picture before that, which it does on machines with
 * two graphics cards. Its renderer is told that there are two, and nothing
 * else in the game is.
 *
 * And the clock: it reads the time nine million times a second. Under Wine
 * each time is a way into the system and back. Here the counter of the
 * processor is read instead, and turned into the same time.
 *
 * And the way to a server: given an address when it is started, the game
 * looks at it no more, it only did before it was published. Here it is told
 * to go there once its menu is open and the player is signed in, just as if
 * the address had been typed into its console.
 *
 * And its recordings: the game can record a match and show it again, but
 * as it was left there is no way to either. Its menu for them wants a
 * sign-in first, a recording goes to a place on the net, and what the
 * engine offers for the start of the program this game passes over, or it
 * breaks the match. Here its own two functions for it are called from
 * inside, once it is ready, and told to keep the recording on the disk,
 * which the engine can do as well: in the folder `Saved/Demos` of the game
 * in the user's documents, a folder for each. Started with -Deck16Record
 * the game records every match that is played on this machine alone, from
 * where it begins; started with -Deck16Replay= and a name it shows that
 * recording, with the bar the game has for it.
 *
 * And its pictures a second: started with -Deck16Fps it is told once what
 * somebody would type into its console for them.
 *
 * And the colours of its films, see film.h.
 *
 * On Windows itself only the way to a server, the recordings and the
 * pictures a second are wanted:
 * built with DECK16_ON_WINDOWS this has nothing of the rest in it. There
 * other parts of the system may ask for the real library by its name as
 * well and be given this one, so what they want of it is passed on.
 *
 * Nothing of the game and nothing of DXMT is changed on the disk.
 *
 * Built by scripts/build-dmg.sh, laid by crates/core/src/wine.rs. */

#define COBJMACROS
#define CINTERFACE
#include <windows.h>
#include <d3d11.h>
#include <psapi.h>
#include <string.h>

/* The module of the game that draws with Direct3D 11, and that loads this. */
#define RENDERER L"UE4-D3D11RHI-Win64-Shipping.dll"

#ifndef DECK16_ON_WINDOWS
#include <x86intrin.h>
#include "film.h"

/* Steps nearer for what also writes its depth: the picture pass. One step
 * is the smallest difference the depth buffer can hold at that distance.
 * With one step a few stripes of grain are left, with eight none. */
#define STEPS 32
/* And for what only tests, after the picture pass has written depth that
 * is already nearer by the steps above. */
#define STEPS_AFTER (2 * STEPS)
#define CONTEXTS 8
#define STATES 256

typedef void (STDMETHODCALLTYPE *targets_fn)(ID3D11DeviceContext *, UINT,
    ID3D11RenderTargetView *const *, ID3D11DepthStencilView *);
typedef void (STDMETHODCALLTYPE *targets_and_more_fn)(ID3D11DeviceContext *, UINT,
    ID3D11RenderTargetView *const *, ID3D11DepthStencilView *, UINT, UINT,
    ID3D11UnorderedAccessView *const *, const UINT *);
typedef void (STDMETHODCALLTYPE *depth_fn)(ID3D11DeviceContext *,
    ID3D11DepthStencilState *, UINT);
typedef void (STDMETHODCALLTYPE *raster_fn)(ID3D11DeviceContext *,
    ID3D11RasterizerState *);
typedef void (STDMETHODCALLTYPE *clear_fn)(ID3D11DeviceContext *);

static targets_fn real_targets;
static targets_and_more_fn real_targets_and_more;
static depth_fn real_depth;
static raster_fn real_raster;
static clear_fn real_clear;

/* What the game has set on a context, and what DXMT was given for it. */
struct context {
    ID3D11DeviceContext *of;
    BOOL picture;                 /* draws into a picture, not only depth */
    int steps;                    /* nearer for the depth test that is set */
    ID3D11RasterizerState *asked; /* by the game */
    ID3D11RasterizerState *given; /* to DXMT */
};
static struct context contexts[CONTEXTS];

/* A rasterizer state of the game, and the same with its depth moved. */
static struct {
    ID3D11RasterizerState *of;
    int steps;
    ID3D11RasterizerState *moved;
} moved[STATES];
static int moved_count;

/* A depth test of the game, and how far what passes it is to be moved. */
static struct {
    ID3D11DepthStencilState *of;
    int steps;
} tests[STATES];
static int tests_count;

static CRITICAL_SECTION one_at_a_time;

static int steps_of(ID3D11DepthStencilState *test)
{
    D3D11_DEPTH_STENCIL_DESC is;
    int i, steps = 0;
    if (!test)
        return 0;
    for (i = 0; i < tests_count; i++)
        if (tests[i].of == test)
            return tests[i].steps;
    ID3D11DepthStencilState_GetDesc(test, &is);
    if (is.DepthEnable) {
        steps = is.DepthWriteMask == D3D11_DEPTH_WRITE_MASK_ALL ? STEPS : STEPS_AFTER;
        /* The game counts depth downwards: greater is nearer. */
        if (is.DepthFunc == D3D11_COMPARISON_LESS_EQUAL)
            steps = -steps;
        else if (is.DepthFunc != D3D11_COMPARISON_GREATER_EQUAL)
            steps = 0;
    }
    if (tests_count < STATES) {
        /* Held, so that no other state gets its address. */
        ID3D11DepthStencilState_AddRef(test);
        tests[tests_count].of = test;
        tests[tests_count].steps = steps;
        tests_count++;
    }
    return steps;
}

static ID3D11RasterizerState *moved_by(ID3D11DeviceContext *context,
    ID3D11RasterizerState *state, int steps)
{
    D3D11_RASTERIZER_DESC is;
    ID3D11Device *device = NULL;
    ID3D11RasterizerState *made = NULL;
    int i;
    for (i = 0; i < moved_count; i++)
        if (moved[i].of == state && moved[i].steps == steps)
            return moved[i].moved;
    if (moved_count == STATES)
        return state;
    if (state) {
        ID3D11RasterizerState_GetDesc(state, &is);
    } else {
        /* What Direct3D draws with when no state is set. */
        ZeroMemory(&is, sizeof is);
        is.FillMode = D3D11_FILL_SOLID;
        is.CullMode = D3D11_CULL_BACK;
        is.DepthClipEnable = TRUE;
    }
    is.DepthBias += steps;
    ID3D11DeviceContext_GetDevice(context, &device);
    if (!device)
        return state;
    ID3D11Device_CreateRasterizerState(device, &is, &made);
    ID3D11Device_Release(device);
    if (!made)
        return state;
    if (state)
        ID3D11RasterizerState_AddRef(state);
    moved[moved_count].of = state;
    moved[moved_count].steps = steps;
    moved[moved_count].moved = made;
    moved_count++;
    return made;
}

/* What is known of a context. One that is seen for the first time is asked
 * what the game has set on it so far. */
static struct context *known(ID3D11DeviceContext *context)
{
    ID3D11RenderTargetView *pictures[D3D11_SIMULTANEOUS_RENDER_TARGET_COUNT];
    ID3D11DepthStencilState *test = NULL;
    struct context *found = NULL;
    UINT reference;
    int i;
    for (i = 0; i < CONTEXTS; i++) {
        if (contexts[i].of == context)
            return &contexts[i];
        if (!contexts[i].of && !found)
            found = &contexts[i];
    }
    if (!found)
        return NULL;
    found->of = context;
    ID3D11DeviceContext_OMGetRenderTargets(context,
        D3D11_SIMULTANEOUS_RENDER_TARGET_COUNT, pictures, NULL);
    found->picture = FALSE;
    for (i = 0; i < D3D11_SIMULTANEOUS_RENDER_TARGET_COUNT; i++) {
        if (pictures[i]) {
            found->picture = TRUE;
            ID3D11RenderTargetView_Release(pictures[i]);
        }
    }
    ID3D11DeviceContext_OMGetDepthStencilState(context, &test, &reference);
    found->steps = steps_of(test);
    if (test)
        ID3D11DepthStencilState_Release(test);
    ID3D11DeviceContext_RSGetState(context, &found->asked);
    /* Held by the game for as long as it is set. */
    if (found->asked)
        ID3D11RasterizerState_Release(found->asked);
    found->given = found->asked;
    return found;
}

/* Gives DXMT the state the game asked for, moved if what is drawn now
 * needs it. Always when the game sets one, else only when it changes. */
static void give(struct context *to, BOOL always)
{
    ID3D11RasterizerState *state = to->asked;
    if (to->picture && to->steps)
        state = moved_by(to->of, state, to->steps);
    if (always || state != to->given) {
        to->given = state;
        real_raster(to->of, state);
    }
}

static void STDMETHODCALLTYPE raster(ID3D11DeviceContext *context,
    ID3D11RasterizerState *state)
{
    struct context *of;
    EnterCriticalSection(&one_at_a_time);
    of = known(context);
    if (of) {
        of->asked = state;
        give(of, TRUE);
    } else {
        real_raster(context, state);
    }
    LeaveCriticalSection(&one_at_a_time);
}

static void with_pictures(ID3D11DeviceContext *context, UINT count,
    ID3D11RenderTargetView *const *pictures)
{
    struct context *of = known(context);
    BOOL any = FALSE;
    UINT i;
    if (!of)
        return;
    for (i = 0; pictures && i < count; i++)
        any |= pictures[i] != NULL;
    if (any != of->picture) {
        of->picture = any;
        give(of, FALSE);
    }
}

static void STDMETHODCALLTYPE targets(ID3D11DeviceContext *context, UINT count,
    ID3D11RenderTargetView *const *pictures, ID3D11DepthStencilView *depth)
{
    EnterCriticalSection(&one_at_a_time);
    /* First, so that a context seen for the first time is asked before. */
    known(context);
    real_targets(context, count, pictures, depth);
    with_pictures(context, count, pictures);
    LeaveCriticalSection(&one_at_a_time);
}

static void STDMETHODCALLTYPE targets_and_more(ID3D11DeviceContext *context,
    UINT count, ID3D11RenderTargetView *const *pictures,
    ID3D11DepthStencilView *depth, UINT first, UINT others,
    ID3D11UnorderedAccessView *const *views, const UINT *counts)
{
    EnterCriticalSection(&one_at_a_time);
    known(context);
    real_targets_and_more(context, count, pictures, depth, first, others, views, counts);
    if (count != D3D11_KEEP_RENDER_TARGETS_AND_DEPTH_STENCIL)
        with_pictures(context, count, pictures);
    LeaveCriticalSection(&one_at_a_time);
}

static void STDMETHODCALLTYPE depth_test(ID3D11DeviceContext *context,
    ID3D11DepthStencilState *test, UINT reference)
{
    struct context *of;
    int steps;
    EnterCriticalSection(&one_at_a_time);
    of = known(context);
    real_depth(context, test, reference);
    steps = steps_of(test);
    if (of && steps != of->steps) {
        of->steps = steps;
        give(of, FALSE);
    }
    LeaveCriticalSection(&one_at_a_time);
}

static void STDMETHODCALLTYPE clear(ID3D11DeviceContext *context)
{
    struct context *of;
    EnterCriticalSection(&one_at_a_time);
    of = known(context);
    real_clear(context);
    if (of) {
        of->picture = FALSE;
        of->steps = 0;
        of->asked = of->given = NULL;
    }
    LeaveCriticalSection(&one_at_a_time);
}

static void instead(void **entry, void *ours, void **real)
{
    DWORD before;
    if (*entry == ours || !VirtualProtect(entry, sizeof *entry, PAGE_READWRITE, &before))
        return;
    *real = *entry;
    *entry = ours;
    VirtualProtect(entry, sizeof *entry, before, &before);
}

/* The time Windows counts, and what the processor counted at that moment.
 * `rate` turns the one into the other, in parts of 2^64. */
static LONGLONG time_then;
static unsigned long long count_then, rate;

static BOOL WINAPI quick_time(LARGE_INTEGER *now)
{
    unsigned __int128 since = __rdtsc() - count_then;
    now->QuadPart = time_then + (LONGLONG)((since * rate) >> 64);
    return TRUE;
}

/* Finds out how fast the processor counts. Both ways to run this program on
 * a Mac pass on a counter of Apple's chips, some power of two times as fast.
 * With any other the game keeps the way it has. */
static BOOL count_is_known(void)
{
    static const double speeds[] = { 24e6, 1e9 };
    LARGE_INTEGER second, before, after;
    unsigned long long from, to;
    double speed;
    int i, twice;
    QueryPerformanceFrequency(&second);
    QueryPerformanceCounter(&before);
    from = __rdtsc();
    Sleep(200);
    QueryPerformanceCounter(&after);
    to = __rdtsc();
    speed = (double)(to - from) * second.QuadPart / (after.QuadPart - before.QuadPart);
    for (i = 0; i < 2; i++) {
        for (twice = 0; twice < 10; twice++) {
            double exact = speeds[i] * (1 << twice);
            if (speed > exact * 0.999 && speed < exact * 1.001) {
                rate = (unsigned long long)(second.QuadPart / exact * 18446744073709551616.0);
                time_then = after.QuadPart;
                count_then = to;
                return TRUE;
            }
        }
    }
    return FALSE;
}

/* Has one part of the game find `ours` where it looks for `real`. */
static void find_instead(HMODULE part, void *real, void *ours)
{
    BYTE *at = (BYTE *)part;
    IMAGE_NT_HEADERS *head = (IMAGE_NT_HEADERS *)(at + ((IMAGE_DOS_HEADER *)at)->e_lfanew);
    DWORD list = head->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT].VirtualAddress;
    IMAGE_IMPORT_DESCRIPTOR *from = (IMAGE_IMPORT_DESCRIPTOR *)(at + list);
    DWORD before;
    void **entry;
    if (!real || !list)
        return;
    for (; from->Name; from++) {
        for (entry = (void **)(at + from->FirstThunk); *entry; entry++) {
            if (*entry == real && VirtualProtect(entry, sizeof *entry, PAGE_READWRITE, &before)) {
                *entry = ours;
                VirtualProtect(entry, sizeof *entry, before, &before);
            }
        }
    }
}

/* For all parts of the game that are there by now. */
static void lay_clock(void)
{
    HMODULE parts[1024];
    char name[MAX_PATH];
    DWORD size, i;
    void *real = (void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"),
        "QueryPerformanceCounter");
    if (!K32EnumProcessModules(GetCurrentProcess(), parts, sizeof parts, &size))
        return;
    if (size > sizeof parts)
        size = sizeof parts;
    for (i = 0; i < size / sizeof *parts; i++)
        if (GetModuleFileNameA(parts[i], name, sizeof name) && strstr(name, "UE4-"))
            find_instead(parts[i], real, (void *)quick_time);
}

/* How many pictures back the answers may be from. The game knows no more
 * than two. */
static int pictures_back = 2;

static void answers_may_be_older(void)
{
    HMODULE asks = GetModuleHandleW(L"UE4-Renderer-Win64-Shipping.dll");
    HMODULE knows = GetModuleHandleW(L"UE4-RHI-Win64-Shipping.dll");
    if (asks && knows)
        find_instead(asks, (void *)GetProcAddress(knows, "?GNumActiveGPUsForRendering@@3HA"),
            &pictures_back);
}

#endif

/* The address of a server, if the game was started with one: the first word
 * with a port, before the first switch. */
static WCHAR server[256];

static BOOL server_is_known(void)
{
    const WCHAR *at = GetCommandLineW();
    BOOL quoted = FALSE, port = FALSE;
    int i;
    /* The program. */
    for (; *at && (quoted || *at != ' '); at++)
        if (*at == '"')
            quoted = !quoted;
    while (!port) {
        while (*at == ' ' || *at == '"')
            at++;
        if (!*at || *at == '-')
            return FALSE;
        for (i = 0; *at && *at != ' ' && *at != '"'; i++, at++) {
            if (i == sizeof server / sizeof *server - 1)
                return FALSE;
            server[i] = *at;
            port |= *at == ':';
        }
        server[i] = 0;
    }
    return TRUE;
}

/* The functions of the game this takes, by the names its parts give them.
 * All of them are asked on the thread the game itself runs on. */
static struct {
    void **engine;
    void **world;
    void *(*player)(void *engine, void *world);
    char (*signed_in)(void *player);
    char (*in_menu)(void *player);
    void (*travel)(void *engine, void *world, const WCHAR *to, int kind);
} of_game;

/* How often the game is asked, and for how long it has to be ready: it has
 * more to do right after the player is signed in. */
#define ASK_EVERY 500
#define READY_FOR 6

static void CALLBACK go(HWND window, UINT message, UINT_PTR id, DWORD now)
{
    static int ready, was_in_menu;
    void *engine = *of_game.engine, *world = *of_game.world, *player;
    (void)message;
    (void)now;
    player = engine && world ? of_game.player(engine, world) : NULL;
    if (!player)
        return;
    if (!of_game.in_menu(player)) {
        /* The player has gone somewhere else meanwhile. */
        if (was_in_menu)
            KillTimer(window, id);
        return;
    }
    was_in_menu = TRUE;
    if (!of_game.signed_in(player)) {
        ready = 0;
        return;
    }
    if (++ready < READY_FOR)
        return;
    KillTimer(window, id);
    of_game.travel(engine, world, server, 0);
}

static BOOL CALLBACK largest_of_game(HWND found, LPARAM largest)
{
    DWORD owner;
    RECT at;
    GetWindowThreadProcessId(found, &owner);
    GetWindowRect(found, &at);
    if (owner == GetCurrentProcessId() && IsWindowVisible(found) && at.right - at.left > 600)
        *(HWND *)largest = found;
    return TRUE;
}

/* Waits for the window of the game, whose thread is the one to ask on. */
static DWORD WINAPI to_server(void *unused)
{
    HMODULE engine = GetModuleHandleW(L"UE4-Engine-Win64-Shipping.dll"), own = NULL;
    HWND window = NULL;
    int i;
    (void)unused;
    if (!engine || !server_is_known())
        return 0;
    for (i = 0; i < 600 && !(window && own); i++) {
        Sleep(500);
        own = GetModuleHandleW(L"UE4-UnrealTournament-Win64-Shipping.dll");
        EnumWindows(largest_of_game, (LPARAM)&window);
    }
    if (!window || !own)
        return 0;
    of_game.engine = (void *)GetProcAddress(engine, "?GEngine@@3PEAVUEngine@@EA");
    of_game.world = (void *)GetProcAddress(engine, "?GWorld@@3VUWorldProxy@@A");
    of_game.player = (void *)GetProcAddress(engine,
        "?GetFirstGamePlayer@UEngine@@QEAAPEAVULocalPlayer@@PEAVUWorld@@@Z");
    of_game.travel = (void *)GetProcAddress(engine,
        "?SetClientTravel@UEngine@@QEAAXPEAVUWorld@@PEB_WW4ETravelType@@@Z");
    of_game.signed_in = (void *)GetProcAddress(own, "?IsLoggedIn@UUTLocalPlayer@@UEBA_NXZ");
    of_game.in_menu = (void *)GetProcAddress(own, "?IsMenuGame@UUTLocalPlayer@@UEAA_NXZ");
    if (of_game.engine && of_game.world && of_game.player && of_game.travel &&
        of_game.signed_in && of_game.in_menu)
        SetTimer(window, (UINT_PTR)&of_game, ASK_EVERY, go);
    return 0;
}

/* A text and a list of texts the way the game holds them: where it is, how
 * many letters with the zero that ends it, and how much room there is. These
 * are only read by it. */
struct text {
    const WCHAR *at;
    int count;
    int room;
};

struct texts {
    const struct text *at;
    int count;
    int room;
};

static struct text text_of(const WCHAR *words)
{
    struct text is = { words, lstrlenW(words) + 1, lstrlenW(words) + 1 };
    return is;
}

/* What follows a word the game was started with, or nothing. */
static const WCHAR *after(const WCHAR *word)
{
    const WCHAR *line = GetCommandLineW();
    int i;
    for (; *line; line++) {
        if (*line != ' ')
            continue;
        for (i = 0; word[i] && line[1 + i] == word[i]; i++)
            ;
        if (!word[i])
            return line + 1 + i;
    }
    return NULL;
}

/* For its recordings, see above. */
static struct {
    void **engine;
    void **world;
    void *(*player)(void *engine, void *world);
    char (*in_menu)(void *player);
    void *(*instance)(void *world);
    char (*begun)(void *world);
    int (*others)(void *world);
    void *(*state)(void *world);
    char (*started)(void *state);
    void (*record)(void *instance, const struct text *name, const struct text *shown,
        const struct texts *more);
    void (*show)(void *instance, const struct text *name, void *world,
        const struct texts *more);
} tape;

/* The recording to show, if the game was started with one. */
static WCHAR shown[128];

/* Keeps a recording on the disk: the place of the engine for that, not the
 * one on the net the game would take. */
#define ON_DISK L"ReplayStreamerOverride=NullNetworkReplayStreaming"

static void CALLBACK roll(HWND window, UINT message, UINT_PTR id, DWORD now)
{
    static void *recorded;
    static int ready;
    void *engine = *tape.engine, *world = *tape.world, *player, *instance, *state;
    struct text on_disk = text_of(ON_DISK), name;
    struct texts more = { &on_disk, 1, 1 };
    WCHAR called[64];
    SYSTEMTIME at;
    (void)message;
    (void)now;
    player = engine && world ? tape.player(engine, world) : NULL;
    instance = player ? tape.instance(world) : NULL;
    if (!instance || !tape.begun(world)) {
        ready = 0;
        return;
    }
    if (shown[0]) {
        /* From its menu, as from its own list of recordings. */
        if (!tape.in_menu(player))
            ready = 0;
        else if (++ready >= READY_FOR) {
            KillTimer(window, id);
            name = text_of(shown);
            tape.show(instance, &name, NULL, &more);
        }
        return;
    }
    /* A match on this machine alone that has begun, each of them once. The
     * next one may live where this one did: it has not begun at first. */
    state = tape.state(world);
    if (tape.in_menu(player) || tape.others(world) || !state || !tape.started(state)) {
        ready = 0;
        recorded = NULL;
        return;
    }
    if (world == recorded || ++ready < READY_FOR)
        return;
    ready = 0;
    recorded = world;
    /* The game puts the name of the map where the two letters stand. */
    GetLocalTime(&at);
    wsprintfW(called, L"%%m-%04d%02d%02d-%02d%02d%02d", at.wYear, at.wMonth, at.wDay,
        at.wHour, at.wMinute, at.wSecond);
    name = text_of(called);
    tape.record(instance, &name, &name, &more);
}

static DWORD WINAPI recordings(void *unused)
{
    HMODULE engine = GetModuleHandleW(L"UE4-Engine-Win64-Shipping.dll"), own = NULL;
    const WCHAR *records = after(L"-Deck16Record"), *name = after(L"-Deck16Replay=");
    HWND window = NULL;
    int i;
    (void)unused;
    for (i = 0; name && name[i] && name[i] != ' ' && name[i] != '"'; i++) {
        if (i == sizeof shown / sizeof *shown - 1)
            return 0;
        shown[i] = name[i];
    }
    if (!engine || !(shown[0] || (records && (!*records || *records == ' '))))
        return 0;
    for (i = 0; i < 600 && !(window && own); i++) {
        Sleep(500);
        own = GetModuleHandleW(L"UE4-UnrealTournament-Win64-Shipping.dll");
        EnumWindows(largest_of_game, (LPARAM)&window);
    }
    if (!window || !own)
        return 0;
    tape.engine = (void *)GetProcAddress(engine, "?GEngine@@3PEAVUEngine@@EA");
    tape.world = (void *)GetProcAddress(engine, "?GWorld@@3VUWorldProxy@@A");
    tape.player = (void *)GetProcAddress(engine,
        "?GetFirstGamePlayer@UEngine@@QEAAPEAVULocalPlayer@@PEAVUWorld@@@Z");
    tape.instance = (void *)GetProcAddress(engine,
        "?GetGameInstance@UWorld@@QEBAPEAVUGameInstance@@XZ");
    tape.begun = (void *)GetProcAddress(engine, "?HasBegunPlay@UWorld@@QEBA_NXZ");
    /* Nothing where it is played on this machine alone. */
    tape.others = (void *)GetProcAddress(engine, "?GetNetMode@UWorld@@QEBA?AW4ENetMode@@XZ");
    tape.state = (void *)GetProcAddress(engine,
        "?GetGameState@UWorld@@QEBAPEAVAGameStateBase@@XZ");
    tape.in_menu = (void *)GetProcAddress(own, "?IsMenuGame@UUTLocalPlayer@@UEAA_NXZ");
    tape.started = (void *)GetProcAddress(own, "?HasMatchStarted@AUTGameState@@UEBA_NXZ");
    tape.record = (void *)GetProcAddress(own,
        "?StartRecordingReplay@UUTGameInstance@@UEAAXAEBVFString@@0AEBV?$TArray@VFString@@VFDefaultAllocator@@@@@Z");
    tape.show = (void *)GetProcAddress(own,
        "?PlayReplay@UUTGameInstance@@UEAAXAEBVFString@@PEAVUWorld@@AEBV?$TArray@VFString@@VFDefaultAllocator@@@@@Z");
    if (tape.engine && tape.world && tape.player && tape.instance && tape.begun &&
        tape.others && tape.state && tape.in_menu && tape.started && tape.record && tape.show)
        SetTimer(window, (UINT_PTR)&tape, ASK_EVERY, roll);
    return 0;
}

#ifdef DECK16_ON_WINDOWS
/* For its pictures a second, see above. */
static struct {
    void **engine;
    void **world;
    void *(*player)(void *engine, void *world);
    char (*begun)(void *world);
    void *(*view)(void *world);
    struct text *(*told)(void *view, struct text *answer, const struct text *command);
    char (*shows)(void *view, const struct text *what);
} counter;

static void CALLBACK count(HWND window, UINT message, UINT_PTR id, DWORD now)
{
    static void *seen;
    static int ready;
    void *engine = *counter.engine, *world = *counter.world, *view;
    struct text command = text_of(L"stat fps"), what = text_of(L"FPS"), answer = { NULL, 0, 0 };
    (void)window;
    (void)message;
    (void)id;
    (void)now;
    if (!engine || !world || !counter.player(engine, world) || !counter.begun(world)) {
        ready = 0;
        return;
    }
    /* Once in every world, when it stands: somebody who takes them away
     * again in the middle of a match is left alone. */
    if (world == seen || ++ready < READY_FOR)
        return;
    /* The player would not know this command, only what it is seen through. */
    view = counter.view(world);
    if (!view)
        return;
    ready = 0;
    seen = world;
    if (!counter.shows(view, &what))
        counter.told(view, &answer, &command);
}

static DWORD WINAPI pictures(void *unused)
{
    HMODULE engine = GetModuleHandleW(L"UE4-Engine-Win64-Shipping.dll");
    const WCHAR *counted = after(L"-Deck16Fps");
    HWND window;
    (void)unused;
    if (!engine || !counted || (*counted && *counted != ' '))
        return 0;
    counter.engine = (void *)GetProcAddress(engine, "?GEngine@@3PEAVUEngine@@EA");
    counter.world = (void *)GetProcAddress(engine, "?GWorld@@3VUWorldProxy@@A");
    counter.player = (void *)GetProcAddress(engine,
        "?GetFirstGamePlayer@UEngine@@QEAAPEAVULocalPlayer@@PEAVUWorld@@@Z");
    counter.begun = (void *)GetProcAddress(engine, "?HasBegunPlay@UWorld@@QEBA_NXZ");
    counter.view = (void *)GetProcAddress(engine,
        "?GetGameViewport@UWorld@@QEBAPEAVUGameViewportClient@@XZ");
    counter.told = (void *)GetProcAddress(engine,
        "?ConsoleCommand@UGameViewportClient@@UEAA?AVFString@@AEBV2@@Z");
    counter.shows = (void *)GetProcAddress(engine,
        "?IsStatEnabled@UGameViewportClient@@UEBA_NAEBVFString@@@Z");
    if (!counter.engine || !counter.world || !counter.player || !counter.begun ||
        !counter.view || !counter.told || !counter.shows)
        return 0;
    /* A window may be another one's forerunner. What is asked on it goes
     * with it. */
    for (;;) {
        window = NULL;
        Sleep(500);
        EnumWindows(largest_of_game, (LPARAM)&window);
        if (window && SetTimer(window, (UINT_PTR)&counter, ASK_EVERY, count))
            while (IsWindow(window))
                Sleep(1000);
    }
}
#endif

#ifndef DECK16_ON_WINDOWS
static DWORD WINAPI films(void *unused)
{
    (void)unused;
    if (GetModuleHandleW(L"UE4-Engine-Win64-Shipping.dll"))
        mend_films();
    return 0;
}
#endif

static void besides(LPTHREAD_START_ROUTINE what)
{
    HANDLE thread = CreateThread(NULL, 0, what, NULL, 0, NULL);
    if (thread)
        CloseHandle(thread);
}

#ifdef DECK16_ON_WINDOWS

static DWORD WINAPI start(void *unused)
{
    WCHAR program[MAX_PATH];
    DWORD length = GetModuleFileNameW(NULL, program, MAX_PATH);
    const WCHAR *name = program + length;
    int i;
    (void)unused;
    /* Only in the game itself, not in the helpers it starts from its folder. */
    while (name > program && name[-1] != '\\')
        name--;
    if (!length || length == MAX_PATH || lstrcmpiW(name, L"UE4-Win64-Shipping.exe"))
        return 0;
    /* What a driver brings along may load this before the game does. */
    for (i = 0; i < 240 && !(GetModuleHandleW(RENDERER) &&
             GetModuleHandleW(L"UE4-Engine-Win64-Shipping.dll")); i++)
        Sleep(250);
    if (GetModuleHandleW(RENDERER)) {
        besides(to_server);
        besides(recordings);
        besides(pictures);
    }
    return 0;
}

/* A function of the library this one lies in front of. */
static FARPROC of_windows(const char *name)
{
    static HMODULE real;
    WCHAR path[MAX_PATH + 16];
    UINT length;
    if (!real) {
        length = GetSystemDirectoryW(path, MAX_PATH);
        if (!length || length > MAX_PATH)
            return NULL;
        lstrcpyW(path + length, L"\\d3d9.dll");
        real = LoadLibraryW(path);
    }
    return real ? GetProcAddress(real, name) : NULL;
}

#define PASSED_ON(kind, otherwise, name, wanted, given) \
    kind WINAPI name wanted \
    { \
        kind (WINAPI *real) wanted = (void *)of_windows(#name); \
        return real ? real given : otherwise; \
    }

PASSED_ON(void *, NULL, Direct3DCreate9, (UINT version), (version))
PASSED_ON(HRESULT, E_NOTIMPL, Direct3DCreate9Ex, (UINT version, void **made), (version, made))
PASSED_ON(void *, NULL, Direct3DCreate9On12, (UINT version, void *list, UINT count),
    (version, list, count))
PASSED_ON(HRESULT, E_NOTIMPL, Direct3DCreate9On12Ex,
    (UINT version, void *list, UINT count, void **made), (version, list, count, made))
PASSED_ON(void *, NULL, Direct3DShaderValidatorCreate9, (void), ())
PASSED_ON(DWORD, 0, D3DPERF_GetStatus, (void), ())
PASSED_ON(BOOL, FALSE, D3DPERF_QueryRepeatFrame, (void), ())

void WINAPI D3DPERF_SetMarker(DWORD colour, LPCWSTR name)
{
    (void)colour;
    (void)name;
}

void WINAPI D3DPERF_SetRegion(DWORD colour, LPCWSTR name)
{
    (void)colour;
    (void)name;
}

void WINAPI D3DPERF_SetOptions(DWORD options)
{
    (void)options;
}

#else

/* All contexts of DXMT find their functions in one table. A device of our
 * own, made and let go at once, shows where that table is. */
static DWORD WINAPI start(void *unused)
{
    typedef HRESULT (WINAPI *create_fn)(IDXGIAdapter *, D3D_DRIVER_TYPE, HMODULE,
        UINT, const D3D_FEATURE_LEVEL *, UINT, UINT, ID3D11Device **,
        D3D_FEATURE_LEVEL *, ID3D11DeviceContext **);
    ID3D11Device *device = NULL;
    ID3D11DeviceContext *context = NULL;
    ID3D11DeviceContextVtbl *table;
    HMODULE direct3d;
    FARPROC create;
    int i;
    (void)unused;
    /* Only in the game itself, not in the helpers it starts from its folder. */
    if (!GetModuleHandleW(RENDERER))
        return 0;
    /* Before the first picture: the renderer is there as soon as this is. */
    answers_may_be_older();
    besides(films);
    besides(to_server);
    besides(recordings);
    direct3d = LoadLibraryW(L"d3d11.dll");
    create = direct3d ? GetProcAddress(direct3d, "D3D11CreateDevice") : NULL;
    if (!create)
        return 0;
    if (FAILED(((create_fn)(void *)create)(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
            D3D11_SDK_VERSION, &device, NULL, &context)) || !context)
        return 0;
    table = context->lpVtbl;
    EnterCriticalSection(&one_at_a_time);
    instead((void **)&table->RSSetState, raster, (void **)&real_raster);
    instead((void **)&table->OMSetRenderTargets, targets, (void **)&real_targets);
    instead((void **)&table->OMSetRenderTargetsAndUnorderedAccessViews,
        targets_and_more, (void **)&real_targets_and_more);
    instead((void **)&table->OMSetDepthStencilState, depth_test, (void **)&real_depth);
    instead((void **)&table->ClearState, clear, (void **)&real_clear);
    LeaveCriticalSection(&one_at_a_time);
    ID3D11DeviceContext_Release(context);
    ID3D11Device_Release(device);
    /* More parts of the game come while it starts. */
    for (i = 0; i < 12 && (i || count_is_known()); i++) {
        lay_clock();
        Sleep(5000);
    }
    return 0;
}

#endif

/* What the game asks this library for: the names of what it draws, for a
 * debugger that is not there. */
int WINAPI D3DPERF_BeginEvent(DWORD colour, LPCWSTR name)
{
    (void)colour;
    (void)name;
    return 0;
}

int WINAPI D3DPERF_EndEvent(void)
{
    return 0;
}

BOOL WINAPI DllMain(HINSTANCE library, DWORD reason, LPVOID unused)
{
    (void)unused;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(library);
#ifndef DECK16_ON_WINDOWS
        InitializeCriticalSection(&one_at_a_time);
#endif
        /* Not here: nothing else may be loaded while this is. */
        besides(start);
    }
    return TRUE;
}
