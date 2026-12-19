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
 * Nothing of the game and nothing of DXMT is changed on the disk.
 *
 * Built by scripts/build-dmg.sh, laid by crates/core/src/wine.rs. */

#define COBJMACROS
#define CINTERFACE
#include <windows.h>
#include <d3d11.h>
#include <psapi.h>
#include <string.h>
#include <x86intrin.h>

/* The module of the game that draws with Direct3D 11, and that loads this. */
#define RENDERER L"UE4-D3D11RHI-Win64-Shipping.dll"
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
    HANDLE thread;
    (void)unused;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(library);
        InitializeCriticalSection(&one_at_a_time);
        /* Not here: nothing else may be loaded while this is. */
        thread = CreateThread(NULL, 0, start, NULL, 0, NULL);
        if (thread)
            CloseHandle(thread);
    }
    return TRUE;
}
