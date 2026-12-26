#!/bin/sh
# Перенос шейдеров Matsynth с WGSL на Slang и сверка с Rust-оригиналом (Linux).
# Нужны slangc (как в CI) и видеокарта Vulkan; без настоящей подойдёт lavapipe:
#   VK_ICD_FILENAMES=/путь/lvp_icd.json sh third_party/matsynth/port/check.sh
set -e
cd "$(dirname "$0")"
inc=../../../crates/reyvec-gpu/shaders/include/matsynth
python3 -I wgsl2slang.py ../src/shaders/tools.wgsl > "$inc/tools.slang"
python3 -I wgsl2slang.py ../src/shaders/solid.wgsl > "$inc/solid.slang"
"${SLANGC:-slangc}" check.slang -target spirv -profile spirv_1_6 -entry main -o /tmp/matsynth-check.spv
cargo run --release -q --manifest-path gpucheck/Cargo.toml -- /tmp/matsynth-check.spv
