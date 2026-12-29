// SPDX-License-Identifier: GPL-3.0-only
//
// d3d8.dll for Unreal II and Unreal Tournament 2003 on Windows, laid beside the game and loaded by it in
// place of the one of Windows, which it hands everything on to.
//
// The game takes the screen for itself, in a size of its days, as its words
// have the same number of pixels on every screen. With the drivers of today
// that ends badly: once another window comes to the front, the game asks for
// its screen back again and again, until the driver of the graphics card
// falls over. So it gets what looks to it like that full screen, and is a
// window without a frame over the whole screen. Its picture is stretched
// over it, no screen is set to anything, and nothing is ever taken away.
//
// With DECK16_SHARP=1 around it the picture is not stretched but drawn as
// large as the screen is. The game knows nothing of it: it still lays out its
// words and its world for the size it asked for, and each place it says to
// draw in is made larger here. It gives nothing in points of the screen.
//
// It also holds the games to the beat of the screen. They have no limit of
// their own that is one, and the drivers do not keep to the wish to wait.
//
//   i686-w64-mingw32-gcc -O2 -s -static-libgcc -shared -o cover.dll cover.c cover.def -lgdi32

#define COBJMACROS
#define CINTERFACE
#include <windows.h>
#include <d3d8.h>

/* How crates/core/src/wine.rs knows this library as ours. */
__declspec(dllexport) const char deck16_cover[] = "Deck16 cover";

static HMODULE real;

static struct {
    HRESULT(WINAPI *create)(IDirect3D8 *, UINT, D3DDEVTYPE, HWND, DWORD,
                            D3DPRESENT_PARAMETERS *, IDirect3DDevice8 **);
    HRESULT(WINAPI *reset)(IDirect3DDevice8 *, D3DPRESENT_PARAMETERS *);
    HRESULT(WINAPI *present)(IDirect3DDevice8 *, const RECT *, const RECT *, HWND,
                             const RGNDATA *);
    HRESULT(WINAPI *mode)(IDirect3DDevice8 *, D3DDISPLAYMODE *);
    HRESULT(WINAPI *front)(IDirect3DDevice8 *, IDirect3DSurface8 *);
    HRESULT(WINAPI *target)(IDirect3DDevice8 *, IDirect3DSurface8 *, IDirect3DSurface8 *);
    HRESULT(WINAPI *place)(IDirect3DDevice8 *, const D3DVIEWPORT8 *);
    HRESULT(WINAPI *placed)(IDirect3DDevice8 *, D3DVIEWPORT8 *);
    HRESULT(WINAPI *clear)(IDirect3DDevice8 *, DWORD, const D3DRECT *, DWORD, D3DCOLOR, float,
                           DWORD);
    void(WINAPI *ramp)(IDirect3DDevice8 *, DWORD, const D3DGAMMARAMP *);
    WNDPROC window;
} before;

/* The full screen the game believes to have. */
static struct {
    BOOL on;
    HWND window;
    int width, height;
    /* How large the picture really is, and whether it is what is drawn on
     * now, and not a small one the game makes for itself. */
    int wide, high;
    BOOL elsewhere;
    D3DVIEWPORT8 told;
    RECT screen;
    WCHAR name[CCHDEVICENAME];
    /* How long a picture stands, in ticks of the clock. 0: no limit. */
    LONGLONG each;
} full;

static struct {
    BOOL known, wanted, set;
    D3DGAMMARAMP own, game;
} light;

/* The brightness the game wishes for is that of the whole screen, and goes
 * whenever the game is not the one in front. */
static void lighten(BOOL on)
{
    HDC screen;
    if (on == light.set || (on && !light.wanted))
        return;
    screen = CreateDCW(L"DISPLAY", full.name, NULL, NULL);
    if (!screen)
        return;
    if (!light.known)
        light.known = GetDeviceGammaRamp(screen, &light.own);
    if (light.known)
        light.set = SetDeviceGammaRamp(screen, on ? &light.game : &light.own) ? on : light.set;
    DeleteDC(screen);
}

/* The beat of a screen, as a fraction: 59.94 is not 60. */
static LONGLONG beat_of(const WCHAR *screen)
{
    DISPLAYCONFIG_PATH_INFO paths[16];
    DISPLAYCONFIG_MODE_INFO modes[32];
    UINT32 many = 16, mode_count = 32, i;
    DEVMODEW now;
    LARGE_INTEGER second;
    QueryPerformanceFrequency(&second);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &many, paths, &mode_count, modes, NULL) ==
        ERROR_SUCCESS)
        for (i = 0; i < many; i++) {
            DISPLAYCONFIG_RATIONAL rate = paths[i].targetInfo.refreshRate;
            DISPLAYCONFIG_SOURCE_DEVICE_NAME name;
            name.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            name.header.size = sizeof name;
            name.header.adapterId = paths[i].sourceInfo.adapterId;
            name.header.id = paths[i].sourceInfo.id;
            if (DisplayConfigGetDeviceInfo(&name.header) == ERROR_SUCCESS && rate.Denominator &&
                rate.Numerator / rate.Denominator >= 24 &&
                !lstrcmpiW(name.viewGdiDeviceName, screen))
                return second.QuadPart * rate.Denominator / rate.Numerator;
        }
    ZeroMemory(&now, sizeof now);
    now.dmSize = sizeof now;
    if (EnumDisplaySettingsW(screen, ENUM_CURRENT_SETTINGS, &now) &&
        now.dmDisplayFrequency >= 24)
        return second.QuadPart / now.dmDisplayFrequency;
    return second.QuadPart / 60;
}

/* Holds a picture back until the last one has stood for one beat. */
static void wait_for_turn(void)
{
    static HANDLE timer;
    static LONGLONG next;
    LARGE_INTEGER now, second, until;
    if (!full.each)
        return;
    if (!timer) {
        /* The exact kind, that Windows has since 2018, or the usual one. */
        timer = CreateWaitableTimerExW(NULL, NULL, 0x00000002, TIMER_ALL_ACCESS);
        if (!timer)
            timer = CreateWaitableTimerW(NULL, FALSE, NULL);
    }
    QueryPerformanceFrequency(&second);
    QueryPerformanceCounter(&now);
    if (now.QuadPart < next) {
        /* The clock may ring late: the last bit is waited out awake. */
        LONGLONG early = second.QuadPart / 1500, left = next - now.QuadPart - early;
        until.QuadPart = -(left * 10000000 / second.QuadPart);
        if (left > 0 && timer && SetWaitableTimer(timer, &until, 0, NULL, NULL, FALSE))
            WaitForSingleObject(timer, 100);
        do {
            YieldProcessor();
            QueryPerformanceCounter(&now);
        } while (now.QuadPart < next);
        next += full.each;
    } else {
        next = now.QuadPart - next < full.each ? next + full.each : now.QuadPart + full.each;
    }
}

static LRESULT CALLBACK over(HWND window, UINT message, WPARAM wide, LPARAM longer)
{
    if (full.on && window == full.window) {
        switch (message) {
        case WM_WINDOWPOSCHANGING: {
            /* Wherever the game lays it: over the screen, and not above
             * the windows of others. */
            WINDOWPOS *place = (WINDOWPOS *)longer;
            if (IsIconic(window) || place->x <= -32000)
                break;
            place->x = full.screen.left;
            place->y = full.screen.top;
            place->cx = full.screen.right - full.screen.left;
            place->cy = full.screen.bottom - full.screen.top;
            place->flags &= ~(SWP_NOMOVE | SWP_NOSIZE);
            if (place->hwndInsertAfter == HWND_TOPMOST)
                place->hwndInsertAfter = HWND_TOP;
            return 0;
        }
        case WM_SIZE:
            /* It would take that for a new size of its picture. */
            return 0;
        case WM_MOUSEMOVE:
        case WM_LBUTTONDOWN:
        case WM_LBUTTONUP:
        case WM_RBUTTONDOWN:
        case WM_RBUTTONUP: {
            int x = (short)LOWORD(longer), y = (short)HIWORD(longer);
            x = MulDiv(x, full.width, full.screen.right - full.screen.left);
            y = MulDiv(y, full.height, full.screen.bottom - full.screen.top);
            longer = MAKELPARAM(x, y);
            break;
        }
        case WM_ACTIVATEAPP:
            lighten(wide != 0);
            break;
        }
    }
    if (message == WM_DESTROY || message == WM_CLOSE)
        lighten(FALSE);
    return IsWindowUnicode(window) ? CallWindowProcW(before.window, window, message, wide, longer)
                                   : CallWindowProcA(before.window, window, message, wide, longer);
}

static BOOL is_larger(void)
{
    return full.on && !full.elsewhere && (full.wide != full.width || full.high != full.height);
}

static int across(int x)
{
    return MulDiv(x, full.wide, full.width);
}

static int down(int y)
{
    return MulDiv(y, full.high, full.height);
}

/* Turns the wish for a full screen into one for a window over the screen,
 * `sharp` in as many points as that has. */
static void as_window(IDirect3D8 *direct, D3DPRESENT_PARAMETERS *wish, HWND window, BOOL sharp)
{
    WCHAR said[4];
    MONITORINFOEXW monitor;
    D3DDISPLAYMODE now;
    if (wish->hDeviceWindow)
        window = wish->hDeviceWindow;
    monitor.cbSize = sizeof monitor;
    full.on = FALSE;
    full.elsewhere = FALSE;
    if (wish->Windowed || !window || !wish->BackBufferWidth || !wish->BackBufferHeight ||
        FAILED(IDirect3D8_GetAdapterDisplayMode(direct, D3DADAPTER_DEFAULT, &now)) ||
        !GetMonitorInfoW(MonitorFromPoint((POINT){ 0, 0 }, MONITOR_DEFAULTTOPRIMARY),
                         (MONITORINFO *)&monitor)) {
        lighten(FALSE);
        return;
    }
    full.window = window;
    full.width = wish->BackBufferWidth;
    full.height = wish->BackBufferHeight;
    full.screen = monitor.rcMonitor;
    full.wide = full.width;
    full.high = full.height;
    if (sharp && GetEnvironmentVariableW(L"DECK16_SHARP", said, 4) == 1 && said[0] == L'1' &&
        full.screen.right - full.screen.left > full.width &&
        full.screen.bottom - full.screen.top > full.height) {
        full.wide = full.screen.right - full.screen.left;
        full.high = full.screen.bottom - full.screen.top;
    }
    full.told = (D3DVIEWPORT8){ 0, 0, full.width, full.height, 0.0f, 1.0f };
    lstrcpynW(full.name, monitor.szDevice, CCHDEVICENAME);
    full.each = wish->FullScreen_PresentationInterval == D3DPRESENT_INTERVAL_IMMEDIATE
                    ? 0
                    : beat_of(full.name);
    if (!before.window) {
        before.window = (WNDPROC)(IsWindowUnicode(window)
                                      ? SetWindowLongW(window, GWL_WNDPROC, (LONG)over)
                                      : SetWindowLongA(window, GWL_WNDPROC, (LONG)over));
    }
    full.on = TRUE;
    SetWindowLongW(window, GWL_STYLE,
                   (GetWindowLongW(window, GWL_STYLE) & ~WS_OVERLAPPEDWINDOW) | WS_POPUP);
    SetWindowLongW(window, GWL_EXSTYLE,
                   GetWindowLongW(window, GWL_EXSTYLE) & ~(WS_EX_CLIENTEDGE | WS_EX_WINDOWEDGE));
    SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
    wish->BackBufferWidth = full.wide;
    wish->BackBufferHeight = full.high;
    wish->Windowed = TRUE;
    wish->hDeviceWindow = window;
    wish->BackBufferFormat = now.Format;
    wish->FullScreen_RefreshRateInHz = 0;
    wish->FullScreen_PresentationInterval = 0;
    if (wish->MultiSampleType == D3DMULTISAMPLE_NONE) {
        wish->SwapEffect = D3DSWAPEFFECT_COPY;
        wish->BackBufferCount = 1;
    }
}

static HRESULT WINAPI reset(IDirect3DDevice8 *device, D3DPRESENT_PARAMETERS *wish)
{
    IDirect3D8 *direct;
    D3DPRESENT_PARAMETERS ours = *wish;
    HRESULT result;
    if (FAILED(IDirect3DDevice8_GetDirect3D(device, &direct)))
        return before.reset(device, wish);
    as_window(direct, &ours, full.window, TRUE);
    result = before.reset(device, &ours);
    if (result == D3DERR_OUTOFVIDEOMEMORY && is_larger()) {
        ours = *wish;
        as_window(direct, &ours, full.window, FALSE);
        result = before.reset(device, &ours);
    }
    IDirect3D8_Release(direct);
    return result;
}

/* What is drawn on from now on: the picture itself, or another one. */
static HRESULT WINAPI target(IDirect3DDevice8 *device, IDirect3DSurface8 *on,
                             IDirect3DSurface8 *depth)
{
    HRESULT result = before.target(device, on, depth);
    IDirect3DSurface8 *picture;
    if (SUCCEEDED(result) && on && full.on &&
        SUCCEEDED(IDirect3DDevice8_GetBackBuffer(device, 0, D3DBACKBUFFER_TYPE_MONO, &picture))) {
        full.elsewhere = on != picture;
        /* The place goes back to the whole of it then. */
        full.told = (D3DVIEWPORT8){ 0, 0, full.width, full.height, 0.0f, 1.0f };
        IDirect3DSurface8_Release(picture);
    }
    return result;
}

static HRESULT WINAPI place(IDirect3DDevice8 *device, const D3DVIEWPORT8 *wish)
{
    D3DVIEWPORT8 ours;
    HRESULT result;
    if (!wish || !is_larger())
        return before.place(device, wish);
    ours = *wish;
    ours.X = across(wish->X);
    ours.Y = down(wish->Y);
    ours.Width = across(wish->X + wish->Width) - ours.X;
    ours.Height = down(wish->Y + wish->Height) - ours.Y;
    result = before.place(device, &ours);
    if (SUCCEEDED(result))
        full.told = *wish;
    return result;
}

static HRESULT WINAPI placed(IDirect3DDevice8 *device, D3DVIEWPORT8 *answer)
{
    HRESULT result = before.placed(device, answer);
    if (SUCCEEDED(result) && is_larger())
        *answer = full.told;
    return result;
}

static HRESULT WINAPI clear(IDirect3DDevice8 *device, DWORD many, const D3DRECT *where, DWORD what,
                            D3DCOLOR color, float depth, DWORD stencil)
{
    HRESULT result = D3D_OK;
    DWORD each;
    if (!many || !where || !is_larger())
        return before.clear(device, many, where, what, color, depth, stencil);
    for (each = 0; each < many && SUCCEEDED(result); each++) {
        D3DRECT ours = { across(where[each].x1), down(where[each].y1), across(where[each].x2),
                         down(where[each].y2) };
        result = before.clear(device, 1, &ours, what, color, depth, stencil);
    }
    return result;
}

static HRESULT WINAPI present(IDirect3DDevice8 *device, const RECT *from, const RECT *to,
                              HWND window, const RGNDATA *dirty)
{
    if (full.on)
        wait_for_turn();
    return before.present(device, from, to, window, dirty);
}

static HRESULT WINAPI mode(IDirect3DDevice8 *device, D3DDISPLAYMODE *answer)
{
    HRESULT result = before.mode(device, answer);
    if (SUCCEEDED(result) && full.on) {
        answer->Width = full.width;
        answer->Height = full.height;
    }
    return result;
}

/* A picture of the screen: that would now be the whole one, in its own size.
 * The game means what it has drawn, in the size it knows. */
static HRESULT WINAPI front(IDirect3DDevice8 *device, IDirect3DSurface8 *into)
{
    IDirect3DSurface8 *drawn, *copy = NULL;
    D3DSURFACE_DESC kind, wanted;
    D3DLOCKED_RECT from, to;
    HRESULT result;
    int row, column;
    if (!full.on)
        return before.front(device, into);
    result = IDirect3DDevice8_GetBackBuffer(device, 0, D3DBACKBUFFER_TYPE_MONO, &drawn);
    if (FAILED(result))
        return result;
    IDirect3DSurface8_GetDesc(drawn, &kind);
    IDirect3DSurface8_GetDesc(into, &wanted);
    result = D3DERR_INVALIDCALL;
    if ((int)wanted.Width >= full.width && (int)wanted.Height >= full.height &&
        (kind.Format == D3DFMT_X8R8G8B8 || kind.Format == D3DFMT_A8R8G8B8))
        result = IDirect3DDevice8_CreateImageSurface(device, kind.Width, kind.Height, kind.Format,
                                                     &copy);
    if (SUCCEEDED(result))
        result = IDirect3DDevice8_CopyRects(device, drawn, NULL, 0, copy, NULL);
    if (SUCCEEDED(result) &&
        SUCCEEDED(result = IDirect3DSurface8_LockRect(copy, &from, NULL, D3DLOCK_READONLY))) {
        if (SUCCEEDED(result = IDirect3DSurface8_LockRect(into, &to, NULL, 0))) {
            for (row = 0; row < full.height; row++) {
                DWORD *line = (DWORD *)((BYTE *)to.pBits + row * to.Pitch);
                const DWORD *drawn_line =
                    (const DWORD *)((BYTE *)from.pBits + down(row) * from.Pitch);
                for (column = 0; column < full.width; column++)
                    line[column] = drawn_line[across(column)];
            }
            IDirect3DSurface8_UnlockRect(into);
        }
        IDirect3DSurface8_UnlockRect(copy);
    }
    if (copy)
        IDirect3DSurface8_Release(copy);
    IDirect3DSurface8_Release(drawn);
    return result;
}

static void WINAPI ramp(IDirect3DDevice8 *device, DWORD flags, const D3DGAMMARAMP *wish)
{
    if (!full.on) {
        before.ramp(device, flags, wish);
        return;
    }
    light.game = *wish;
    light.wanted = TRUE;
    light.set = FALSE;
    lighten(GetForegroundWindow() == full.window);
}

/* Puts `ours` into a table of functions, and keeps what was there. */
static void take(void *slot, void *ours, void *was)
{
    DWORD access;
    if (*(void **)slot == ours || !VirtualProtect(slot, sizeof ours, PAGE_READWRITE, &access))
        return;
    *(void **)was = *(void **)slot;
    *(void **)slot = ours;
    VirtualProtect(slot, sizeof ours, access, &access);
}

static HRESULT WINAPI create(IDirect3D8 *direct, UINT card, D3DDEVTYPE type, HWND focus,
                             DWORD flags, D3DPRESENT_PARAMETERS *wish, IDirect3DDevice8 **device)
{
    D3DPRESENT_PARAMETERS ours = *wish;
    HRESULT result;
    as_window(direct, &ours, focus, TRUE);
    result = before.create(direct, card, type, focus, flags, &ours, device);
    if (FAILED(result) && is_larger()) {
        ours = *wish;
        as_window(direct, &ours, focus, FALSE);
        result = before.create(direct, card, type, focus, flags, &ours, device);
    }
    if (SUCCEEDED(result)) {
        IDirect3DDevice8Vtbl *can = (*device)->lpVtbl;
        take(&can->Reset, reset, &before.reset);
        take(&can->Present, present, &before.present);
        take(&can->GetDisplayMode, mode, &before.mode);
        take(&can->GetFrontBuffer, front, &before.front);
        take(&can->SetGammaRamp, ramp, &before.ramp);
        take(&can->SetRenderTarget, target, &before.target);
        take(&can->SetViewport, place, &before.place);
        take(&can->GetViewport, placed, &before.placed);
        take(&can->Clear, clear, &before.clear);
    } else {
        full.on = FALSE;
    }
    return result;
}

static FARPROC of_windows(const char *name)
{
    if (!real) {
        WCHAR path[MAX_PATH];
        UINT length = GetSystemDirectoryW(path, MAX_PATH - 10);
        if (!length || length > MAX_PATH - 10)
            return NULL;
        lstrcpyW(path + length, L"\\d3d8.dll");
        real = LoadLibraryW(path);
    }
    return real ? GetProcAddress(real, name) : NULL;
}

IDirect3D8 *WINAPI our_create8(UINT version)
{
    IDirect3D8 *(WINAPI *make)(UINT) = (void *)of_windows("Direct3DCreate8");
    IDirect3D8 *direct = make ? make(version) : NULL;
    if (direct)
        take(&direct->lpVtbl->CreateDevice, create, &before.create);
    return direct;
}

HRESULT WINAPI our_pixel(const DWORD *code, const D3DCAPS8 *caps, BOOL all, char **errors)
{
    HRESULT(WINAPI *ask)(const DWORD *, const D3DCAPS8 *, BOOL, char **) =
        (void *)of_windows("ValidatePixelShader");
    return ask ? ask(code, caps, all, errors) : E_FAIL;
}

HRESULT WINAPI our_vertex(const DWORD *code, const DWORD *declaration, const D3DCAPS8 *caps,
                          BOOL all, char **errors)
{
    HRESULT(WINAPI *ask)(const DWORD *, const DWORD *, const D3DCAPS8 *, BOOL, char **) =
        (void *)of_windows("ValidateVertexShader");
    return ask ? ask(code, declaration, caps, all, errors) : E_FAIL;
}

BOOL WINAPI DllMain(HINSTANCE library, DWORD reason, LPVOID unused)
{
    (void)unused;
    if (reason == DLL_PROCESS_ATTACH)
        DisableThreadLibraryCalls(library);
    else if (reason == DLL_PROCESS_DETACH)
        lighten(FALSE);
    return TRUE;
}
