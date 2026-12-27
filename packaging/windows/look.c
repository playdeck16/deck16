// SPDX-License-Identifier: GPL-3.0-only
//
// How the installer for Windows looks: the dark of Deck16, its cut corners and
// its cyan. A plug-in for NSIS, which still does all of the installing. The
// buttons, ticks and texts stay the ones of Windows, so keyboard and screen
// readers work as ever; only the paint is ours. Everything is drawn from
// outlines, sharp at every scale of the screen. Should this library not load,
// a plain installer is left.
//
// Sizes are those at 100 percent. crates/app/windows/look.nsh calls it.

#define UNICODE
#define _UNICODE
#define WINVER 0x0A00
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <gdiplus/gdiplus.h>

#include "logo.h" // scripts/build-windows.sh makes it from logo-paths.json

// What NSIS hands to a plug-in.
typedef struct Text {
    struct Text *next;
    WCHAR text[1];
} Text;
typedef struct {
    void *flags;
    int (__stdcall *run)(int, HWND);
    void (__stdcall *path)(WCHAR *);
    int (__stdcall *stay)(HMODULE, UINT_PTR (*)(int));
} Extra;
#define CALL(name) \
    void __cdecl name(HWND parent, int room, WCHAR *vars, Text **stack, Extra *extra)

enum { WIDE = 700, HIGH = 440, ART = 240, LEFT = 276, TOP = 40, RIGHT = 664, FOOT = 368, BUTTON = 44 };
enum Kind { HIDDEN, TITLE, WORDS, SMALL, PRIMARY, SECONDARY, TICK, BAR, FIELD, LIST, PERCENT, WRONG };

#define BACK RGB(10, 13, 18)
#define INK RGB(238, 243, 246)
#define SOFT RGB(201, 211, 217)
#define MUTE RGB(154, 167, 176)
#define DEEP RGB(20, 26, 34)
#define ON_CYAN RGB(3, 22, 27)
#define AMBER RGB(255, 191, 71)

typedef struct {
    HWND window;
    int kind, x, y, w, h;
    BOOL hover;
} Item;

static HINSTANCE library;
static HWND frame, page;
static Item items[48];
static int count;
static UINT dpi = 96;
static HFONT fonts[4];
static HBRUSH back;
static HBITMAP art;
static BOOL last, opened;
// The bar: how far it is drawn, and what it waits for.
static double shown;
static ULONGLONG total, before;
static BOOL busy;
static double sweep;

static int px(double size) { return (int)(size * dpi / 96 + (size < 0 ? -.5 : .5)); }

static Item *find(HWND window) {
    for (int i = 0; i < count; i++)
        if (items[i].window == window) return &items[i];
    return NULL;
}

// ------------------------------------------------------------------ drawing

typedef struct {
    HDC target, dc;
    HBITMAP map;
    HGDIOBJ old;
    RECT area;
    GpGraphics *pen;
} Sheet;

// Draws beside the screen first, so nothing flickers.
static void open_sheet(Sheet *s, HDC target, RECT area) {
    s->target = target;
    s->area = area;
    s->dc = CreateCompatibleDC(target);
    s->map = CreateCompatibleBitmap(target, area.right - area.left, area.bottom - area.top);
    s->old = SelectObject(s->dc, s->map);
    RECT all = {0, 0, area.right - area.left, area.bottom - area.top};
    FillRect(s->dc, &all, back);
    GdipCreateFromHDC(s->dc, &s->pen);
    GdipSetSmoothingMode(s->pen, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(s->pen, PixelOffsetModeHalf);
}

static void close_sheet(Sheet *s, BOOL keep) {
    GdipDeleteGraphics(s->pen);
    if (s->target && !keep)
        BitBlt(s->target, s->area.left, s->area.top, s->area.right - s->area.left,
               s->area.bottom - s->area.top, s->dc, 0, 0, SRCCOPY);
    SelectObject(s->dc, s->old);
    DeleteDC(s->dc);
    if (!keep) DeleteObject(s->map);
}

static void fill(GpGraphics *pen, GpPath *path, ARGB from, ARGB to, float high) {
    GpPointF a = {0, 0}, b = {0, high < 1 ? 1 : high};
    GpBrush *brush = NULL;
    if (from == to) GdipCreateSolidFill(from, (GpSolidFill **)&brush);
    else GdipCreateLineBrush(&a, &b, from, to, WrapModeTileFlipXY, (GpLineGradient **)&brush);
    GdipFillPath(pen, brush, path);
    GdipDeleteBrush(brush);
}

// The shape of Deck16: cut at the top left and the bottom right.
static GpPath *cut(float x, float y, float w, float h, float c) {
    GpPointF p[] = {{x + c, y}, {x + w, y}, {x + w, y + h - c}, {x + w - c, y + h}, {x, y + h}, {x, y + c}};
    GpPath *path;
    GdipCreatePath(FillModeAlternate, &path);
    GdipAddPathPolygon(path, p, 6);
    return path;
}

// The outlines of the logo know only M, L and Z.
static void outline(GpGraphics *pen, const char *d, float x, float y, float scale, ARGB color) {
    GpPath *path;
    GpPointF p[64];
    int n = 0;
    GdipCreatePath(FillModeAlternate, &path);
    while (*d) {
        if (*d == 'M') n = 0;
        if (*d == 'Z') {
            GdipAddPathPolygon(path, p, n);
            d++;
            continue;
        }
        float v[2];
        d++;
        for (int i = 0; i < 2; i++) {
            float whole = 0, step = 0;
            while (*d == ' ' || *d == ',') d++;
            for (; (*d >= '0' && *d <= '9') || *d == '.'; d++) {
                if (*d == '.') { step = 1; continue; }
                whole = whole * 10 + (*d - '0');
                step *= 10;
            }
            v[i] = step ? whole / step : whole;
        }
        if (n < 64) p[n++] = (GpPointF){x + v[0] * scale, y + v[1] * scale};
    }
    fill(pen, path, color, color, 1);
    GdipDeletePath(path);
}

static void line(GpGraphics *pen, const float *p, int n, ARGB color, float wide, BOOL closed) {
    GpPen *stroke;
    GpPath *path;
    GpPointF q[8];
    for (int i = 0; i < n; i++) q[i] = (GpPointF){p[2 * i], p[2 * i + 1]};
    GdipCreatePen1(color, wide, UnitWorld, &stroke);
    GdipCreatePath(FillModeAlternate, &path);
    if (closed) GdipAddPathPolygon(path, q, n);
    else GdipAddPathLine2(path, q, n);
    GdipDrawPath(pen, stroke, path);
    GdipDeletePath(path);
    GdipDeletePen(stroke);
}

// The picture on the left. Made once for every scale of the screen.
static void draw_art(void) {
    if (art) DeleteObject(art);
    HDC screen = GetDC(NULL);
    Sheet s;
    open_sheet(&s, screen, (RECT){0, 0, px(ART), px(HIGH)});
    GpGraphics *pen = s.pen;
    float k = dpi / 96.f;
    GdipScaleWorldTransform(pen, k, k, MatrixOrderPrepend);

    // A glow behind the logo.
    GpPath *glow;
    GpPathGradient *light;
    int one = 1;
    ARGB edge = 0x0046d3ea;
    GdipCreatePath(FillModeAlternate, &glow);
    GdipAddPathEllipse(glow, 0, 0, 240, 400);
    GdipCreatePathGradientFromPath(glow, &light);
    GdipSetPathGradientCenterColor(light, 0x4446d3ea);
    GdipSetPathGradientSurroundColorsWithCount(light, &edge, &one);
    GdipFillPath(pen, (GpBrush *)light, glow);
    GdipDeleteBrush((GpBrush *)light);
    GdipDeletePath(glow);

    for (int i = 0; i < 9; i++)
        line(pen, (float[]){-120 + i * 34.f, 440, -10 + i * 34.f, 330}, 2, 0x1746d3ea, 1, FALSE);
    line(pen, (float[]){8, 74, 42, 40, 232, 40, 232, 330, 198, 364, 8, 364}, 6, 0x1a46d3ea, 1, TRUE);
    line(pen, (float[]){24, 86, 54, 56, 216, 56, 216, 318, 186, 348, 24, 348}, 6, 0x3346d3ea, 1, TRUE);
    line(pen, (float[]){24, 108, 24, 86, 54, 56, 78, 56}, 4, 0xe646d3ea, 2, FALSE);
    line(pen, (float[]){216, 296, 216, 318, 186, 348, 162, 348}, 4, 0xe646d3ea, 2, FALSE);

    // 40 units wide, 100 on the screen. The name below it is 212 units wide.
    outline(pen, LOGO_form, 70, 112, 2.5f, 0xff50daee);
    outline(pen, LOGO_letter, 70, 112, 2.5f, 0xff03161b);
    outline(pen, LOGO_number, 70, 112, 2.5f, 0xff03161b);
    outline(pen, LOGO_deck, 48.2f, 224, .68f, 0xffeef3f6);
    outline(pen, LOGO_sixteen, 48.2f, 224, .68f, 0xff46d3ea);
    art = s.map;
    close_sheet(&s, TRUE);
    ReleaseDC(NULL, screen);
}

static void letters(HDC dc, const WCHAR *text, RECT area, int font, COLORREF color, UINT how) {
    HGDIOBJ old = SelectObject(dc, fonts[font]);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color);
    DrawTextW(dc, text, -1, &area, how);
    SelectObject(dc, old);
}

static void draw_button(const DRAWITEMSTRUCT *d, const Item *item) {
    Sheet s;
    WCHAR text[96];
    BOOL off = d->itemState & ODS_DISABLED, down = d->itemState & ODS_SELECTED;
    BOOL focus = (d->itemState & ODS_FOCUS) && !(d->itemState & ODS_NOFOCUSRECT);
    open_sheet(&s, d->hDC, d->rcItem);
    float w = s.area.right - s.area.left, h = s.area.bottom - s.area.top, k = dpi / 96.f;
    float c = item->w ? 9 * k : 12 * k;
    COLORREF ink = INK;
    GpPath *whole = cut(0, 0, w, h, c);
    if (item->kind == PRIMARY && !off) {
        fill(s.pen, whole, 0xff6be3f4, 0xff2fbfd8, h);
        ink = ON_CYAN;
        if (down) fill(s.pen, whole, 0x30000000, 0x30000000, h);
        else if (focus) fill(s.pen, whole, 0x40ffffff, 0x40ffffff, h);
        else if (item->hover) fill(s.pen, whole, 0x33ffffff, 0x33ffffff, h);
    } else if (off) {
        fill(s.pen, whole, 0x1cffffff, 0x1cffffff, h);
        ink = RGB(110, 120, 128);
    } else {
        fill(s.pen, whole, 0xff535659, 0xff535659, h);
        ARGB in = down ? 0xff0c1116 : focus ? 0xff434e56 : item->hover ? 0xff1a242c : 0xff0c1116;
        GpPath *inner = cut(k, k, w - 2 * k, h - 2 * k, c - k * .4f);
        fill(s.pen, inner, in, in, h);
        GdipDeletePath(inner);
    }
    GdipDeletePath(whole);
    GdipFlush(s.pen, FlushIntentionSync);
    GetWindowTextW(d->hwndItem, text, 96);
    // Windows marks the letter to press with an ampersand.
    letters(s.dc, text, (RECT){0, 0, (int)w, (int)h - px(1)}, item->w ? 2 : 3, ink,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_HIDEPREFIX);
    close_sheet(&s, FALSE);
}

static void draw_tick(HWND window, HDC target, const Item *item) {
    Sheet s;
    RECT area;
    WCHAR text[200];
    GetClientRect(window, &area);
    open_sheet(&s, target, area);
    LRESULT state = SendMessageW(window, BM_GETSTATE, 0, 0);
    BOOL on = SendMessageW(window, BM_GETCHECK, 0, 0) == BST_CHECKED;
    float k = dpi / 96.f, size = 20 * k, y = (float)((int)((area.bottom - size) / 2));
    GpPath *box = cut(0, y, size, size, 5 * k);
    if (on) fill(s.pen, box, 0xff46d3ea, 0xff46d3ea, 1);
    else {
        fill(s.pen, box, 0xff6a747b, 0xff6a747b, 1);
        GpPath *inner = cut(k, y + k, size - 2 * k, size - 2 * k, 4.6f * k);
        fill(s.pen, inner, 0xff141a22, 0xff141a22, 1);
        GdipDeletePath(inner);
    }
    if (item->hover || (state & BST_FOCUS)) fill(s.pen, box, 0x33ffffff, 0x33ffffff, 1);
    GdipDeletePath(box);
    if (on)
        line(s.pen, (float[]){5.2f * k, y + 10.4f * k, 8.6f * k, y + 13.8f * k, 14.8f * k, y + 6.6f * k}, 3,
             0xff03161b, 2.2f * k, FALSE);
    GdipFlush(s.pen, FlushIntentionSync);
    GetWindowTextW(window, text, 200);
    area.left = px(30);
    letters(s.dc, text, area, 1, SOFT, DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_HIDEPREFIX);
    close_sheet(&s, FALSE);
}

// Where Deck16 goes. Too long a path loses its middle.
static void draw_field(HWND window, HDC target) {
    Sheet s;
    RECT area;
    WCHAR text[MAX_PATH];
    GetClientRect(window, &area);
    open_sheet(&s, target, area);
    GpPath *whole = cut(0, 0, area.right, area.bottom, 9 * dpi / 96.f);
    fill(s.pen, whole, 0xff141a22, 0xff141a22, 1);
    GdipDeletePath(whole);
    GdipFlush(s.pen, FlushIntentionSync);
    GetWindowTextW(window, text, MAX_PATH);
    area.left += px(14);
    area.right -= px(14);
    letters(s.dc, text, area, 2, SOFT, DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS | DT_NOPREFIX);
    close_sheet(&s, FALSE);
}

// ------------------------------------------------------------------ the bar

static ULONGLONG written(void) {
    IO_COUNTERS io = {0};
    GetProcessIoCounters(GetCurrentProcess(), &io);
    return io.WriteTransferCount;
}

// How much is done, from 0 to 1. NSIS counts its steps, and a big file is one
// of them; so where the size is known, what has been written counts.
static double done(HWND bar) {
    if (total) {
        double part = (double)(written() - before) / total;
        return part > 1 ? 1 : part;
    }
    LRESULT most = SendMessageW(bar, PBM_GETRANGE, FALSE, 0);
    return most > 0 ? (double)SendMessageW(bar, PBM_GETPOS, 0, 0) / most : 0;
}

static void draw_bar(HWND window, HDC target) {
    Sheet s;
    RECT area;
    GetClientRect(window, &area);
    open_sheet(&s, target, area);
    float w = area.right, h = area.bottom, c = h * .45f;
    GpPath *whole = cut(0, 0, w, h, c);
    fill(s.pen, whole, 0xff1c242d, 0xff1c242d, h);
    GdipSetClipPath(s.pen, whole, CombineModeReplace);
    float from = 0, wide = w * (float)shown;
    if (busy) {
        wide = w * .32f;
        from = (float)((w + wide) * sweep) - wide;
    }
    if (wide >= 1) {
        GpPath *part = cut(from, 0, wide, h, busy ? c : 0);
        fill(s.pen, part, 0xff6be3f4, 0xff2fbfd8, h);
        GdipDeletePath(part);
    }
    GdipDeletePath(whole);
    close_sheet(&s, FALSE);
}

static void move_bar(HWND bar) {
    double old = shown;
    if (busy) {
        sweep += .012;
        if (sweep > 1) sweep = 0;
    } else {
        double to = done(bar);
        shown += (to - shown) * .18;
        if (to - shown < .002) shown = to;
    }
    if (busy || (int)(old * 2000) != (int)(shown * 2000)) InvalidateRect(bar, NULL, FALSE);
    for (int i = 0; i < count; i++) {
        if (items[i].kind != PERCENT) continue;
        WCHAR now[16] = L"", there[16];
        if (!busy) wsprintfW(now, L"%d\x202f%%", (int)(shown * 100));
        GetWindowTextW(items[i].window, there, 16);
        if (lstrcmpW(now, there)) SetWindowTextW(items[i].window, now);
    }
}

// ------------------------------------------------------------------ windows

static int width_of(HWND window, int font) {
    WCHAR text[96];
    SIZE size = {0};
    HDC dc = GetDC(window);
    HGDIOBJ old = SelectObject(dc, fonts[font]);
    GetWindowTextW(window, text, 96);
    GetTextExtentPoint32W(dc, text, lstrlenW(text), &size);
    SelectObject(dc, old);
    ReleaseDC(window, dc);
    return size.cx;
}

static HFONT font_of(int kind) {
    return fonts[kind == TITLE ? 0 : kind == PRIMARY || kind == SECONDARY || kind == TICK || kind == WORDS ? 1 : 2];
}

// Puts everything where it belongs, in the scale of the screen.
static void lay_out(void) {
    int right = px(RIGHT);
    for (int kind = PRIMARY; kind <= SECONDARY; kind++)
        for (int i = 0; i < count; i++) {
            Item *item = &items[i];
            // The buttons at the foot are as wide as their words, from the right.
            if (item->kind != kind || item->w) continue;
            if (!IsWindowEnabled(item->window)) continue;
            int wide = width_of(item->window, 3) + px(44);
            if (wide < px(120)) wide = px(120);
            SetWindowPos(item->window, NULL, right - wide, px(FOOT), wide, px(BUTTON), SWP_NOZORDER | SWP_NOACTIVATE);
            right -= wide + px(12);
        }
    for (int i = 0; i < count; i++) {
        Item *item = &items[i];
        if (!item->w) continue;
        if (item->kind != HIDDEN) SendMessageW(item->window, WM_SETFONT, (WPARAM)font_of(item->kind), TRUE);
        SetWindowPos(item->window, NULL, px(item->x), px(item->y), px(item->x + item->w) - px(item->x),
                     px(item->y + item->h) - px(item->y), SWP_NOZORDER | SWP_NOACTIVATE);
    }
    if (page)
        SetWindowPos(page, NULL, px(LEFT), px(TOP), px(RIGHT) - px(LEFT), px(FOOT - 12) - px(TOP),
                     SWP_NOZORDER | SWP_NOACTIVATE);
    RedrawWindow(frame, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
}

static HFONT font(double size, int weight) {
    return CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0,
                       weight > 400 ? L"Segoe UI Semibold" : L"Segoe UI");
}

static void set_scale(UINT now) {
    dpi = now ? now : 96;
    for (int i = 0; i < 4; i++)
        if (fonts[i]) DeleteObject(fonts[i]);
    fonts[0] = font(28, 600);
    fonts[1] = font(15, 400);
    fonts[2] = font(13, 400);
    fonts[3] = font(15, 600);
    draw_art();
}

static LRESULT CALLBACK item_proc(HWND window, UINT message, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR data) {
    Item *item = find(window);
    if (message == WM_NCDESTROY) {
        RemoveWindowSubclass(window, item_proc, id);
        if (item) *item = items[--count];
        return DefSubclassProc(window, message, w, l);
    }
    if (!item) return DefSubclassProc(window, message, w, l);
    BOOL button = item->kind == PRIMARY || item->kind == SECONDARY;
    switch (message) {
    case WM_WINDOWPOSCHANGING:
        // NSIS shows its own parts again with every page.
        if (item->kind == HIDDEN) ((WINDOWPOS *)l)->flags &= ~SWP_SHOWWINDOW;
        break;
    case WM_ERASEBKGND:
        if (button || item->kind == TICK || item->kind == BAR || item->kind == FIELD) return 1;
        break;
    case WM_MOUSEMOVE:
        if (!item->hover && (button || item->kind == TICK)) {
            TRACKMOUSEEVENT leave = {sizeof leave, TME_LEAVE, window, 0};
            item->hover = TRUE;
            TrackMouseEvent(&leave);
            InvalidateRect(window, NULL, FALSE);
        }
        break;
    case WM_MOUSELEAVE:
        item->hover = FALSE;
        InvalidateRect(window, NULL, FALSE);
        break;
    case WM_SETCURSOR:
        if (button || item->kind == TICK) {
            SetCursor(LoadCursorW(NULL, IDC_HAND));
            return TRUE;
        }
        break;
    case WM_GETDLGCODE:
        // Return presses the button that has the keyboard, not always the first.
        if (button && l && ((MSG *)l)->wParam == VK_RETURN) return DLGC_BUTTON | DLGC_WANTMESSAGE;
        break;
    case WM_KEYDOWN:
        if (button && w == VK_RETURN) {
            PostMessageW(window, BM_CLICK, 0, 0);
            return 0;
        }
        break;
    case WM_ENABLE:
        // What cannot be pressed at the foot is not there at all.
        if (button && !item->w) {
            LRESULT answer = DefSubclassProc(window, message, w, l);
            ShowWindow(window, w ? SW_SHOWNA : SW_HIDE);
            lay_out();
            return answer;
        }
        break;
    case WM_SETTEXT: {
        LRESULT answer = DefSubclassProc(window, message, w, l);
        if (button && !item->w) lay_out();
        // Without this the old words would shine through the new ones.
        InvalidateRect(window, NULL, TRUE);
        return answer;
    }
    case WM_TIMER:
        if (item->kind == BAR && w == 16) {
            move_bar(window);
            return 0;
        }
        break;
    case WM_PAINT:
        if (item->kind == TICK || item->kind == BAR || item->kind == FIELD) {
            PAINTSTRUCT p;
            HDC dc = BeginPaint(window, &p);
            if (item->kind == BAR) draw_bar(window, dc);
            else if (item->kind == FIELD) draw_field(window, dc);
            else draw_tick(window, dc, item);
            EndPaint(window, &p);
            return 0;
        }
        break;
    case BM_SETCHECK:
    case BM_SETSTATE:
    case WM_SETFOCUS:
    case WM_KILLFOCUS:
        // A box to tick paints itself at once with these, in the old way.
        if (item->kind == TICK) {
            SendMessageW(window, WM_SETREDRAW, FALSE, 0);
            LRESULT answer = DefSubclassProc(window, message, w, l);
            SendMessageW(window, WM_SETREDRAW, TRUE, 0);
            InvalidateRect(window, NULL, FALSE);
            return answer;
        }
        break;
    }
    return DefSubclassProc(window, message, w, l);
}

static COLORREF color_of(int kind) {
    return kind == TITLE ? INK : kind == SMALL || kind == PERCENT ? MUTE : kind == WRONG ? AMBER : SOFT;
}

// The window and the page in it answer the same questions.
static LRESULT CALLBACK dialog_proc(HWND window, UINT message, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR data) {
    switch (message) {
    case WM_NCDESTROY:
        RemoveWindowSubclass(window, dialog_proc, id);
        if (window == page) page = NULL;
        break;
    case WM_ERASEBKGND: {
        RECT area;
        GetClientRect(window, &area);
        FillRect((HDC)w, &area, back);
        if (window == frame && art) {
            HDC from = CreateCompatibleDC((HDC)w);
            HGDIOBJ old = SelectObject(from, art);
            BitBlt((HDC)w, 0, 0, px(ART), px(HIGH), from, 0, 0, SRCCOPY);
            SelectObject(from, old);
            DeleteDC(from);
        }
        return 1;
    }
    case WM_CTLCOLORDLG:
        return (LRESULT)back;
    case WM_CTLCOLORSTATIC:
    case WM_CTLCOLOREDIT:
    case WM_CTLCOLORLISTBOX:
    case WM_CTLCOLORBTN: {
        Item *item = find((HWND)l);
        SetTextColor((HDC)w, color_of(item ? item->kind : WORDS));
        SetBkColor((HDC)w, BACK);
        return (LRESULT)back;
    }
    case WM_DRAWITEM: {
        Item *item = find(((DRAWITEMSTRUCT *)l)->hwndItem);
        if (item && (item->kind == PRIMARY || item->kind == SECONDARY)) {
            draw_button((DRAWITEMSTRUCT *)l, item);
            return TRUE;
        }
        break;
    }
    case WM_COMMAND:
        // Done: whoever closes the last page has not given up.
        if (window == frame && last && LOWORD(w) == IDCANCEL) {
            opened = FALSE;
            last = FALSE;
            PostMessageW(frame, 0x408, 1, 0);
            return 0;
        }
        break;
    case WM_DPICHANGED:
        if (window == frame) {
            RECT *to = (RECT *)l;
            set_scale(LOWORD(w));
            SetWindowPos(window, NULL, to->left, to->top, to->right - to->left, to->bottom - to->top,
                         SWP_NOZORDER | SWP_NOACTIVATE);
            lay_out();
            return 0;
        }
        break;
    }
    return DefSubclassProc(window, message, w, l);
}

static void take(HWND window, int kind, int x, int y, int w, int h) {
    if (!window) return;
    Item *item = find(window);
    if (!item) {
        if (count == 48) return;
        item = &items[count++];
        SetWindowSubclass(window, item_proc, 1, 0);
    }
    *item = (Item){window, kind, x, y, w, h, FALSE};
    LONG style = GetWindowLongW(window, GWL_STYLE);
    switch (kind) {
    case HIDDEN:
        ShowWindow(window, SW_HIDE);
        break;
    case PRIMARY:
    case SECONDARY:
        SetWindowLongW(window, GWL_STYLE, (style & ~BS_TYPEMASK) | BS_OWNERDRAW);
        SendMessageW(window, WM_SETFONT, (WPARAM)fonts[1], FALSE);
        break;
    case TICK:
        SetWindowTheme(window, L" ", L" ");
        break;
    case TITLE:
    case WORDS:
    case SMALL:
    case WRONG:
        SetWindowLongW(window, GWL_STYLE, (style & ~SS_TYPEMASK) | SS_LEFT | SS_NOPREFIX);
        break;
    case PERCENT:
        SetWindowLongW(window, GWL_STYLE, (style & ~SS_TYPEMASK) | SS_RIGHT);
        break;
    case BAR:
        SetWindowTheme(window, L" ", L" ");
        SetWindowLongW(window, GWL_EXSTYLE, 0);
        SetWindowLongW(window, GWL_STYLE, style & ~WS_BORDER);
        SetTimer(window, 16, 16, NULL);
        break;
    case LIST:
        SetWindowTheme(window, L"DarkMode_Explorer", NULL);
        SendMessageW(window, LVM_SETBKCOLOR, 0, DEEP);
        SendMessageW(window, LVM_SETTEXTBKCOLOR, 0, DEEP);
        SendMessageW(window, LVM_SETTEXTCOLOR, 0, MUTE);
        break;
    }
}

// -------------------------------------------------------- what NSIS can call

static UINT_PTR stay_here(int message) { return 0; }

static WCHAR *pop(Text **stack, Text **used) {
    Text *top = *stack;
    if (!top) return L"";
    *stack = top->next;
    *used = top;
    return top->text;
}

static INT_PTR number(Text **stack) {
    Text *used = NULL;
    const WCHAR *text = pop(stack, &used);
    INT_PTR value = 0;
    BOOL minus = *text == '-';
    for (text += minus; *text >= '0' && *text <= '9'; text++) value = value * 10 + (*text - '0');
    if (used) GlobalFree(used);
    return minus ? -value : value;
}

static void push(Text **stack, int value) {
    Text *top = GlobalAlloc(GPTR, sizeof *top + 32);
    if (!top) return;
    wsprintfW(top->text, L"%d", value);
    top->next = *stack;
    *stack = top;
}

// look::window: makes the window ours. Once, before the first page.
CALL(window) {
    GdiplusStartupInput want = {1, NULL, FALSE, FALSE};
    ULONG_PTR token;
    extra->stay(library, stay_here);
    if (GdiplusStartup(&token, &want, NULL)) return;
    frame = parent;
    back = CreateSolidBrush(BACK);

    // What only newer versions of Windows know is asked for by name.
    HMODULE user = GetModuleHandleW(L"user32.dll");
    UINT (WINAPI *scale)(HWND) = (void *)GetProcAddress(user, "GetDpiForWindow");
    BOOL (WINAPI *leave_scale)(HWND, int, int) = (void *)GetProcAddress(user, "SetDialogDpiChangeBehavior");
    BOOL (WINAPI *adjust)(RECT *, DWORD, BOOL, DWORD, UINT) = (void *)GetProcAddress(user, "AdjustWindowRectExForDpi");
    HDC screen = GetDC(NULL);
    set_scale(scale ? scale(parent) : (UINT)GetDeviceCaps(screen, LOGPIXELSX));
    ReleaseDC(NULL, screen);
    if (leave_scale) leave_scale(parent, 1, 1);

    BOOL dark = TRUE;
    COLORREF caption = BACK;
    DwmSetWindowAttribute(parent, 20, &dark, sizeof dark);
    DwmSetWindowAttribute(parent, 35, &caption, sizeof caption);

    // Everything NSIS has there except the two buttons.
    for (HWND w = GetWindow(parent, GW_CHILD); w; w = GetWindow(w, GW_HWNDNEXT)) {
        int id = GetDlgCtrlID(w);
        if (id != IDOK && id != IDCANCEL && id != 1018) take(w, HIDDEN, 0, 0, 0, 0);
    }
    // The way back is shown again by NSIS itself where it shows no page before,
    // so it gets no size either.
    SetWindowPos(GetDlgItem(parent, 3), NULL, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE);
    take(GetDlgItem(parent, IDOK), PRIMARY, 0, 0, 0, 0);
    take(GetDlgItem(parent, IDCANCEL), SECONDARY, 0, 0, 0, 0);
    // NSIS makes its pages as big as this one is.
    SetWindowPos(GetDlgItem(parent, 1018), NULL, px(LEFT), px(TOP), px(RIGHT) - px(LEFT), px(FOOT - 12) - px(TOP),
                 SWP_NOZORDER | SWP_HIDEWINDOW);
    SetWindowSubclass(parent, dialog_proc, 1, 0);

    RECT size = {0, 0, px(WIDE), px(HIGH)};
    DWORD style = GetWindowLongW(parent, GWL_STYLE), more = GetWindowLongW(parent, GWL_EXSTYLE);
    if (adjust) adjust(&size, style, FALSE, more, dpi);
    else AdjustWindowRectEx(&size, style, FALSE, more);
    MONITORINFO on = {.cbSize = sizeof on};
    GetMonitorInfoW(MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST), &on);
    int w = size.right - size.left, h = size.bottom - size.top;
    SetWindowPos(parent, NULL, (on.rcWork.left + on.rcWork.right - w) / 2, (on.rcWork.top + on.rcWork.bottom - h) / 2,
                 w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    lay_out();
}

// look::page <page>: the page that is about to be shown.
CALL(page_) {
    page = (HWND)number(stack);
    last = FALSE;
    SetWindowSubclass(page, dialog_proc, 1, 0);
    // A page of NSIS brings its own things along, in its own places.
    for (HWND w = GetWindow(page, GW_CHILD); w; w = GetWindow(w, GW_HWNDNEXT)) take(w, HIDDEN, 0, 0, 0, 0);
}

// look::put <window> <kind> <x> <y> <width> <height>
CALL(put) {
    HWND window = (HWND)number(stack);
    int v[5];
    for (int i = 0; i < 5; i++) v[i] = (int)number(stack);
    take(window, v[0], v[1], v[2], v[3], v[4]);
    if (v[0] != HIDDEN) ShowWindow(window, SW_SHOWNA);
}

// look::ready: everything is there now.
CALL(ready) { lay_out(); }

// look::last: this page is the end, both buttons lead out.
CALL(last_) {
    last = opened = TRUE;
    // NSIS took the cross away while it was at work.
    EnableMenuItem(GetSystemMenu(parent, FALSE), SC_CLOSE, MF_BYCOMMAND | MF_ENABLED);
}

// look::opened: 1 if the first button did it.
CALL(opened_) { push(stack, opened); }

// look::files <KB>: from now on the bar shows how much of that is written.
// NSIS unpacks everything into one file beside it first, bit by bit, so all of
// it is written twice.
CALL(files) {
    total = (ULONGLONG)number(stack) * 1024 * 2;
    before = written();
    busy = FALSE;
}

// look::busy <0 or 1>: at work, nobody knows for how long.
CALL(busy_) { busy = number(stack) != 0; }

BOOL WINAPI DllMain(HINSTANCE self, DWORD why, void *reserved) {
    if (why == DLL_PROCESS_ATTACH) library = self;
    return TRUE;
}
