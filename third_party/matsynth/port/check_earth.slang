// Проверка переноса земли (Мт.5): earth_look на тысячах точек каждой почвы против
// earth::look на Rust (gpucheck с аргументом earth).
#include "../../../crates/reyvec-gpu/shaders/include/matsynth/tools.slang"
#include "../../../crates/reyvec-gpu/shaders/include/matsynth/earth.slang"
[[vk::binding(0, 0)]] StructuredBuffer<EarthAt> points;
[[vk::binding(1, 0)]] RWStructuredBuffer<EarthLook> seen;
[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID)
{
    uint n, stride;
    points.GetDimensions(n, stride);
    if (id.x < n)
        seen[id.x] = earth_look(points[id.x]);
}
