/* SPDX-License-Identifier: GPL-3.0-only
 *
 * The right colours for the films of a game under Mach9. Its part that turns
 * the colours of a film into those of a screen gets every other eight pixels
 * wrong when brightness and colour lie apart from each other, which is how
 * films are kept. With the two woven together it is right. So it is told
 * that they are, and every picture is woven before it is handed over.
 *
 * Part of near.c. */

#include <mfapi.h>
#include <mftransform.h>

/* What does this work, whoever makes it: CLSID_CColorConvertDMO. */
static const GUID turns_colours = { 0x98230571, 0x0087, 0x4204,
    { 0xb0, 0x20, 0x32, 0x82, 0x53, 0x8e, 0x57, 0xd3 } };
static const GUID a_transform = { 0xbf94c121, 0x5b05, 0x4e6f,
    { 0x80, 0x00, 0xba, 0x59, 0x89, 0x61, 0x41, 0x4d } };
/* Names of things a film says about itself, as mfapi.h has them. */
static const GUID its_kind = { 0xf7e34c9a, 0x42e8, 0x4714,
    { 0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5 } };
static const GUID its_size = { 0x1652c33d, 0xd6b2, 0x4012,
    { 0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d } };
static const GUID its_row = { 0x644b4e48, 0x1e02, 0x4516,
    { 0xb0, 0xeb, 0xc0, 0x1c, 0xa9, 0xd4, 0x9a, 0xc6 } };
static const GUID its_bytes = { 0xdad3ab78, 0x1990, 0x408b,
    { 0xbc, 0xe2, 0xeb, 0xa6, 0x73, 0xda, 0xcc, 0x10 } };

#define FILMS 16
#define CODE(a, b, c, d) ((DWORD)(a) | (DWORD)(b) << 8 | (DWORD)(c) << 16 | (DWORD)(d) << 24)

typedef HRESULT (WINAPI *make_type_fn)(IMFMediaType **);
typedef HRESULT (WINAPI *make_sample_fn)(IMFSample **);
typedef HRESULT (WINAPI *make_buffer_fn)(DWORD, IMFMediaBuffer **);

static struct {
    make_type_fn type;
    make_sample_fn sample;
    make_buffer_fn buffer;
    HRESULT (STDMETHODCALLTYPE *set)(IMFTransform *, DWORD, IMFMediaType *, DWORD);
    HRESULT (STDMETHODCALLTYPE *give)(IMFTransform *, DWORD, IMFSample *, DWORD);
    CRITICAL_SECTION one;
    /* The films that are woven, by what turns their colours. */
    struct { IMFTransform *of; DWORD kind; UINT32 wide, high; } films[FILMS];
    int next;
} film;

static HRESULT STDMETHODCALLTYPE film_set(IMFTransform *of, DWORD stream,
    IMFMediaType *asked, DWORD flags)
{
    IMFMediaType *woven = NULL;
    UINT64 size = 0;
    GUID kind;
    HRESULT done;
    int i;
    if (!asked || FAILED(IMFMediaType_GetGUID(asked, &its_kind, &kind)) ||
        FAILED(IMFMediaType_GetUINT64(asked, &its_size, &size)) ||
        (kind.Data1 != CODE('I', '4', '2', '0') && kind.Data1 != CODE('I', 'Y', 'U', 'V') &&
         kind.Data1 != CODE('Y', 'V', '1', '2') && kind.Data1 != CODE('N', 'V', '1', '2')) ||
        FAILED(film.type(&woven))) {
        kind.Data1 = 0;
        done = film.set(of, stream, asked, flags);
    } else {
        GUID other = kind;
        other.Data1 = CODE('Y', 'U', 'Y', '2');
        IMFMediaType_CopyAllItems(asked, (IMFAttributes *)woven);
        IMFMediaType_SetGUID(woven, &its_kind, &other);
        IMFMediaType_DeleteItem(woven, &its_row);
        IMFMediaType_DeleteItem(woven, &its_bytes);
        done = film.set(of, stream, woven, flags);
        IMFMediaType_Release(woven);
        if (FAILED(done)) {
            kind.Data1 = 0;
            done = film.set(of, stream, asked, flags);
        }
    }
    /* Only asked whether it could. */
    if (FAILED(done) || flags & MFT_SET_TYPE_TEST_ONLY)
        return done;
    EnterCriticalSection(&film.one);
    for (i = 0; i < FILMS && film.films[i].of != of; i++)
        ;
    if (i == FILMS && kind.Data1)
        i = film.next++ % FILMS;
    if (i < FILMS) {
        film.films[i].of = kind.Data1 ? of : NULL;
        film.films[i].kind = kind.Data1;
        film.films[i].wide = (UINT32)(size >> 32);
        film.films[i].high = (UINT32)size;
    }
    LeaveCriticalSection(&film.one);
    return done;
}

/* One picture with brightness and colour woven together. */
static void weave(BYTE *to, const BYTE *from, DWORD kind, UINT32 wide, UINT32 high)
{
    const BYTE *colour = from + (size_t)wide * high;
    const size_t quarter = (size_t)wide * high / 4;
    UINT32 x, y;
    for (y = 0; y < high; y++) {
        const BYTE *bright = from + (size_t)y * wide;
        if (kind == CODE('N', 'V', '1', '2')) {
            const BYTE *both = colour + (size_t)(y / 2) * wide;
            for (x = 0; x < wide; x++) {
                *to++ = bright[x];
                *to++ = both[x];
            }
        } else {
            const BYTE *blue = colour + (size_t)(y / 2) * (wide / 2), *red = blue + quarter;
            if (kind == CODE('Y', 'V', '1', '2')) {
                const BYTE *other = blue;
                blue = red;
                red = other;
            }
            for (x = 0; x < wide; x += 2) {
                *to++ = bright[x];
                *to++ = blue[x / 2];
                *to++ = bright[x + 1];
                *to++ = red[x / 2];
            }
        }
    }
}

static HRESULT STDMETHODCALLTYPE film_give(IMFTransform *of, DWORD stream,
    IMFSample *picture, DWORD flags)
{
    IMFMediaBuffer *has = NULL, *gets = NULL;
    IMFSample *woven = NULL;
    DWORD kind = 0, length = 0;
    UINT32 wide = 0, high = 0;
    BYTE *from = NULL, *to = NULL;
    LONGLONG when;
    HRESULT done = E_FAIL;
    int i;
    EnterCriticalSection(&film.one);
    for (i = 0; i < FILMS; i++) {
        if (film.films[i].of == of) {
            kind = film.films[i].kind;
            wide = film.films[i].wide;
            high = film.films[i].high;
        }
    }
    LeaveCriticalSection(&film.one);
    if (!kind || !picture)
        return film.give(of, stream, picture, flags);
    if (wide % 2 || high % 2 || FAILED(IMFSample_ConvertToContiguousBuffer(picture, &has)))
        return E_FAIL;
    if (SUCCEEDED(IMFMediaBuffer_Lock(has, &from, NULL, &length))) {
        if (length >= (UINT64)wide * high * 3 / 2 && SUCCEEDED(film.sample(&woven)) &&
            SUCCEEDED(film.buffer(wide * high * 2, &gets)) &&
            SUCCEEDED(IMFMediaBuffer_Lock(gets, &to, NULL, NULL))) {
            weave(to, from, kind, wide, high);
            IMFMediaBuffer_Unlock(gets);
            IMFMediaBuffer_SetCurrentLength(gets, wide * high * 2);
            done = IMFSample_AddBuffer(woven, gets);
        }
        IMFMediaBuffer_Unlock(has);
    }
    IMFMediaBuffer_Release(has);
    if (gets)
        IMFMediaBuffer_Release(gets);
    if (SUCCEEDED(done)) {
        if (SUCCEEDED(IMFSample_GetSampleTime(picture, &when)))
            IMFSample_SetSampleTime(woven, when);
        if (SUCCEEDED(IMFSample_GetSampleDuration(picture, &when)))
            IMFSample_SetSampleDuration(woven, when);
        done = film.give(of, stream, woven, flags);
    }
    if (woven)
        IMFSample_Release(woven);
    return done;
}

static void instead(void **entry, void *ours, void **real);

/* Called once, before the first film, on a thread of its own. The one it
 * makes is kept: its functions are those of all others. */
static void mend_films(void)
{
    IMFTransform *one = NULL;
    HMODULE plat = LoadLibraryW(L"mfplat.dll");
    if (!plat || FAILED(CoInitializeEx(NULL, COINIT_MULTITHREADED)))
        return;
    film.type = (make_type_fn)(void *)GetProcAddress(plat, "MFCreateMediaType");
    film.sample = (make_sample_fn)(void *)GetProcAddress(plat, "MFCreateSample");
    film.buffer = (make_buffer_fn)(void *)GetProcAddress(plat, "MFCreateMemoryBuffer");
    if (!film.type || !film.sample || !film.buffer ||
        FAILED(CoCreateInstance(&turns_colours, NULL, CLSCTX_INPROC_SERVER, &a_transform,
            (void **)&one)))
        return;
    InitializeCriticalSection(&film.one);
    instead((void **)&one->lpVtbl->ProcessInput, film_give, (void **)&film.give);
    instead((void **)&one->lpVtbl->SetInputType, film_set, (void **)&film.set);
}
