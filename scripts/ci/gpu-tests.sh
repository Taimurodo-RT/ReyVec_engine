#!/usr/bin/env bash
# CI check: every test of reyvec-gpu, each in its own process, as many at once as there
# are CPU cores. In one process the software Vulkan driver keeps growing (10 GB after
# 6 minutes), and a GitHub machine with 16 GB shuts down in the middle of the run.
# Usage: scripts/ci/gpu-tests.sh
set -euo pipefail

cd "$(dirname "$0")/../.."
OUT=$(mktemp -d)
export OUT
cargo test -p reyvec-gpu --no-run --message-format=json-render-diagnostics >"$OUT/build.json"
jq -r 'select(.reason == "compiler-artifact" and .profile.test and .executable != null) | .executable' \
  "$OUT/build.json" >"$OUT/bins"
test -s "$OUT/bins"

# Tests run from the crate folder, as cargo does.
cd crates/reyvec-gpu
while read -r bin; do
  "$bin" --list --format terse | sed -n 's/: test$//p' | sed "s|^|$bin |"
done <"$OUT/bins" >"$OUT/tests"
total=$(wc -l <"$OUT/tests")
echo "tests: $total"
test "$total" -gt 0

one() {
  local bin=$1 name=$2 log start code=0
  log="$OUT/${name//:/_}.log"
  start=$SECONDS
  "$bin" "$name" --exact --include-ignored --nocapture >"$log" 2>&1 || code=$?
  # A name that matched nothing also exits with 0.
  if [ "$code" -eq 0 ] && grep -aq "test result: ok. 1 passed" "$log"; then
    echo "ok $name ($((SECONDS - start)) s)"
  else
    echo "$name" >>"$OUT/failed"
    { echo "FAILED $name (exit code $code)"; cat "$log"; echo "--- end of $name ---"; } >"$log.failed"
    cat "$log.failed"
  fi
}
export -f one
xargs -P "$(nproc)" -L 1 bash -c 'one "$@"' _ <"$OUT/tests"

if [ -s "$OUT/failed" ]; then
  echo "failed: $(wc -l <"$OUT/failed") of $total"
  cat "$OUT/failed"
  exit 1
fi
echo "all $total passed"
cd ../..
cargo test -p reyvec-gpu --doc
