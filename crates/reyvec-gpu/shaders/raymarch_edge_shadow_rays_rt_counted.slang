// Проход «raymarch_edge_shadow_rays_rt» со счётчиками лучей (7.18д2): как
// raymarch_edge_shadow_rays_rt.slang, но считает шаги и вычисления сцены
// (include/counters.slang).
// Точка входа [shader("compute")] cs_main — из подключённого файла (build.rs ищет эту пометку).
#define SPACE_COUNTERS 1
#define SPACE_RAY_QUERY 1
#include "raymarch_edge_shadow_rays.slang"
