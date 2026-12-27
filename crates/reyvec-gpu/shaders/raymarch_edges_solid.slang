// Проход «края 3D» со сплошными материалами (0028, Matsynth): тот же raymarch_edges.slang,
// но лучи краёв красят точку материалом из формул, как освещение raymarch_shade_solid.slang.
// Без этого пиксели на краях предметов получали простой цвет материала: светлый контур.
// Точка входа [shader("compute")] cs_main — из подключённого файла (build.rs ищет эту пометку).
#define REYVEC_SOLID 1
// Лучей краёв несколько на пиксель: каждому один расчёт материала без рельефа.
#define REYVEC_SOLID_SINGLE 1
#include "raymarch_edges.slang"
