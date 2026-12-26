// Проход «отражения 3D» со сплошными материалами (0028, Matsynth): тот же
// raymarch_reflect.slang, но точка в отражении красится материалом из формул. Без этого
// хром отражал предметы их простым цветом (серыми).
// Точка входа [shader("compute")] cs_main — из подключённого файла (build.rs ищет эту пометку).
#define REYVEC_SOLID 1
#include "raymarch_reflect.slang"
