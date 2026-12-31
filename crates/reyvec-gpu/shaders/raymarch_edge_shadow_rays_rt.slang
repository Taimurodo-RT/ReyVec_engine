// Проход «raymarch_edge_shadow_rays» через RT-ядра: тот же шейдер, что
// raymarch_edge_shadow_rays.slang, но лучи тени краёв спрашивают и деревья RT — коробки
// предметов (опыт Р1) и треугольники моделей (Тр.1б, `model_rays_blocked` в
// include/shadow3d.slang). Движок собирает этот вариант, только если видеокарта умеет
// ray query, и берёт его, пока в кадре есть дерево треугольников моделей.
// Точка входа [shader("compute")] cs_main — из подключённого файла (build.rs ищет эту пометку).
#define SPACE_RAY_QUERY 1
#include "raymarch_edge_shadow_rays.slang"
