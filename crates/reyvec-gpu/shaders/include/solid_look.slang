// Сплошные материалы Matsynth без привязок (решение 0028): solid_look_once(SolidAt).
// Её подключает solid_material.slang; проверка переноса third_party/matsynth/port/check.sh
// сверяет именно эту функцию с Rust-оригиналом.

#ifndef REYVEC_SOLID_LOOK
#define REYVEC_SOLID_LOOK

#include "matsynth/tools.slang"
#include "matsynth/solid.slang"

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
        SolidRaw r = solid_raw(a, at);
        h[i] = r.h;
        if (i == 0)
            w = r;
    }
    let hu = (h[1] - h[0]) / e;
    let hv = (h[2] - h[0]) / e;
    return SolidLook(clamp(w.c, float3(0.003), float3(0.92)), normalize(a.n - u * hu - v * hv),
                     clamp(w.r, 0.04, 1.0), w.h, solid_metalness(a));
}

#endif
