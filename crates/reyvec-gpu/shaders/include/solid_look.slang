// Сплошные материалы Matsynth без привязок (решение 0028): solid_look_once(SolidAt).
// Её подключает solid_material.slang; проверка переноса third_party/matsynth/port/check.sh
// сверяет именно эту функцию с Rust-оригиналом.

#ifndef REYVEC_SOLID_LOOK
#define REYVEC_SOLID_LOOK

#include "matsynth/tools.slang"
#include "matsynth/solid.slang"
#include "matsynth/earth.slang"

// Почва (Мт.5, источник 1 записи): номер материала — 0x100 | номер почвы, глубина под
// нетронутой поверхностью — в half_.x, живой покров — в burn (у почвы нет огня и куска).
// Всё это кладёт solid_piece_at (solid_material.slang); точка куска у почвы — точка мира.
static const uint SOLID_EARTH = 0x100u;

EarthAt solid_earth_at(SolidAt a)
{
    EarthAt e;
    e.p = a.p;
    e.deep = a.half_.x;
    e.n = a.n;
    e.px = a.px;
    e.earth = a.matter & 0xffu;
    e.loose = 0.0;
    e.sat = a.wet;
    e.film = 0.0;
    e.wear = a.wear;
    e.cover = a.burn;
    return e;
}

// solid_raw любого источника: Matsynth или почва (как solid_material::look_earth).
SolidRaw solid_any_raw(SolidAt a, float3 q)
{
    if (a.matter >= SOLID_EARTH)
        return earth_raw(solid_earth_at(a), q);
    return solid_raw(a, q);
}

float solid_any_metalness(SolidAt a)
{
    return a.matter >= SOLID_EARTH ? 0.0 : solid_metalness(a);
}

// Как solid_look в matsynth/solid.slang, но три пробы рельефа — циклом: у solid_look
// три вызова solid_raw, и компилятор вставлял бы всё тело материала трижды (шейдер
// вдвое больше и дольше собирается). Числа те же: сверено на lavapipe.
SolidLook solid_look_once(SolidAt a)
{
    let e = max(a.px, 0.00012);
    let t = select(abs(a.n.x) < 0.8, float3(1.0, 0.0, 0.0), float3(0.0, 1.0, 0.0));
    let u = normalize(t - a.n * dot(t, a.n));
    let v = cross(a.n, u);
    SolidRaw w;
    float h[3];
    [loop]
    for (int i = 0; i < 3; i++)
    {
        float3 at = a.p + (i == 1 ? u * e : (i == 2 ? v * e : float3(0.0)));
        SolidRaw r = solid_any_raw(a, at);
        h[i] = r.h;
        if (i == 0)
            w = r;
    }
    let hu = (h[1] - h[0]) / e;
    let hv = (h[2] - h[0]) / e;
    return SolidLook(clamp(w.c, float3(0.003), float3(0.92)), normalize(a.n - u * hu - v * hv),
                     clamp(w.r, 0.04, 1.0), w.h, solid_any_metalness(a));
}

#endif
