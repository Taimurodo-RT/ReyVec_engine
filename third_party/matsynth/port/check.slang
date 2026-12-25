// Проверка переноса: solid_look_once (её зовёт движок) на тысячах точек, как в
// tests/solid_gpu.rs Matsynth.
#include "../../../crates/reyvec-gpu/shaders/include/solid_look.slang"
[[vk::binding(0, 0)]] StructuredBuffer<SolidAt> points;
[[vk::binding(1, 0)]] RWStructuredBuffer<SolidLook> seen;
[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID)
{
    uint n, stride;
    points.GetDimensions(n, stride);
    if (id.x < n)
        seen[id.x] = solid_look_once(points[id.x]);
}
