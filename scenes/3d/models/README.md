# Модели для сцен 3D

- `machine.glb` — простой станок для проверки загрузки glTF (задача 8.14). Собран скриптом
  `machine.py` (`python3 machine.py` пишет файл заново). Своя работа, CC0.
- `machine-lod.glb` — тот же станок, собранный IsoClay с двумя дальними версиями (узлы
  `IsoClay_LOD1`, `IsoClay_LOD2`) и шестью формами столкновений (`UCX_IsoClay`) для проверки
  С.9п. Своя работа, CC0.
- `crate.glb` — деревянный ящик с текстурой цвета (картинка PNG 64×64 внутри файла) для
  проверки текстур (задача 8.14б2). Собран скриптом `crate.py`. Своя работа, CC0.
- `foliage.glb` — куст из скрещённых листов с прозрачными дырами (`alphaMode` MASK), кирпичная
  стенка с картой нормалей, светящаяся лампочка и стальной куб (задача Мк.1). Собран
  скриптом `foliage.py`. Своя работа, CC0.
- `glass.glb` — зелёное стекло (`KHR_materials_transmission`, `KHR_materials_ior`), красная
  полупрозрачная плёнка (`alphaMode` BLEND) и прозрачная коробка для прохода «стекло 3D»
  (Мк.3). Собрана скриптом `glass.py`. Своя работа, CC0.
- `ящик-кистью.glb` — `crate.glb`, покрашенный кистью материала IsoClay (Мт.4а): весь дуб,
  верх подпален, левый бок мокрый (кисть красит целыми треугольниками, у ящика их 12). Материалы в файле
  называются `matter:oak`, `matter:oak,burn=0.70`, `matter:oak,wet=1.00` — по ним движок
  рисует сплошные материалы. Своя работа, CC0.

## Модели, которые собрал Роман (2026-12-27)

Проверка 3D на настоящих ассетах (сцены `scenes/3d/geroi.rspace` и
`scenes/3d/podzemelie.rspace`). Остальной набор (Bistro, Poly Haven, материалы Khronos,
растения, город) лежит только на ПК Романа: он большой, а у части моделей лицензия не
позволяет класть их сюда.

- `geroi/Knight.glb`, `geroi/Rogue.glb` — KayKit Character Pack: Adventurers 1.0, Kay
  Lousberg, CC0 1.0, https://github.com/KayKit-Game-Assets/KayKit-Character-Pack-Adventures-1.0.
  Изменено: рост 1,8 м, части слиты в одну сетку, анимации отобраны и переименованы
  (Idle, Walk, Run, Jump, Strike, Fall, Land, JumpStart, Hit, Death, Block, Interact),
  Climb сделана заново.
- `geroi/Skeleton_Minion.glb` — KayKit Character Pack: Skeletons 1.0, Kay Lousberg, CC0 1.0,
  https://github.com/KayKit-Game-Assets/KayKit-Character-Pack-Skeletons-1.0. Изменено так же.
- `geroi/Fox.glb` — Fox из Khronos glTF Sample Assets,
  https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/Fox. Модель
  PixelMannen (CC0), скелет и анимации tomkranis (CC-BY 4.0), перевод в glTF @AsoboStudio и
  @scurest (CC-BY 4.0). Лицензия файла: CC-BY 4.0. Изменено: масштаб 0,0075, анимация
  Survey названа Idle.
- `podzemelie/*.glb` (25 деталей: стены, углы, пол, потолок, лестницы, перила, дверь, факел,
  флаг) — KayKit Dungeon Remastered 1.0, Kay Lousberg, CC0 1.0,
  https://github.com/KayKit-Game-Assets/KayKit-Dungeon-Remastered-1.0. Изменено: повёрнуто и
  сдвинуто под клетку 4 × 4 м, этаж 4 м, добавлены точки `SOCKET_` и формы столкновений `UCX_`.
