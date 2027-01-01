#!/usr/bin/env bash
# CI check: every test of reyvec-gpu and reyvec-gpu-lab (Ar.5a), each in its own process, as many at once as there
# are CPU cores. In one process the software Vulkan driver keeps growing (10 GB after
# 6 minutes), and a GitHub machine with 16 GB shuts down in the middle of the run.
#
# The tests can be split between several CI jobs (SHARD of COUNT). Times of the last run
# (scripts/ci/gpu-test-times.txt) split them evenly: the longest test goes to the job with
# the least work so far, and every job starts its longest tests first, so no long test is
# left alone at the end. A test missing from the file counts as 30 s.
# Usage: scripts/ci/gpu-tests.sh [SHARD COUNT]   (default: 1 1, all tests)
set -euo pipefail

SHARD=${1:-1}
COUNT=${2:-1}
cd "$(dirname "$0")/../.."
TIMES="$PWD/scripts/ci/gpu-test-times.txt"
OUT=$(mktemp -d)
export OUT
cargo test -p reyvec-gpu -p reyvec-gpu-lab --no-run --message-format=json-render-diagnostics \
  >"$OUT/build.json"
# "binary crate-folder": every test runs from its crate folder, as cargo does.
jq -r 'select(.reason == "compiler-artifact" and .profile.test and .executable != null)
  | "\(.executable) \(.manifest_path | sub("/Cargo.toml$"; ""))"' \
  "$OUT/build.json" >"$OUT/dirs"
cut -d' ' -f1 "$OUT/dirs" >"$OUT/bins"
test -s "$OUT/bins"

while read -r bin; do
  "$bin" --list --format terse | sed -n 's/: test$//p' | sed "s|^|$bin |"
done <"$OUT/bins" >"$OUT/all"
total=$(wc -l <"$OUT/all")
echo "tests: $total"
test "$total" -gt 0

# "seconds bin name", longest first; then greedy split between the jobs.
awk -v shard="$SHARD" -v count="$COUNT" '
  FNR == NR { if ($0 !~ /^#/ && NF == 2) known[$2] = $1; next }
  { t = ($2 in known) ? known[$2] : 30; print t, $1, $2 }
' "$TIMES" "$OUT/all" | sort -k1,1rn -k3 | awk -v shard="$SHARD" -v count="$COUNT" '
  {
    best = 1
    for (i = 2; i <= count; i++) if (load[i] < load[best]) best = i
    load[best] += $1
    if (best == shard) print $2, $3
  }
  END { printf "job %d of %d: about %d s of tests\n", shard, count, load[shard] > "/dev/stderr" }
' >"$OUT/tests"
mine=$(wc -l <"$OUT/tests")
echo "this job: $mine of $total"

one() {
  local bin=$1 name=$2 log start code=0
  log="$OUT/${name//:/_}.log"
  start=$SECONDS
  cd "$(grep -F "$bin " "$OUT/dirs" | cut -d' ' -f2)"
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
if [ "$mine" -gt 0 ]; then
  xargs -P "$(nproc)" -L 1 bash -c 'one "$@"' _ <"$OUT/tests"
fi

if [ -s "$OUT/failed" ]; then
  echo "failed: $(wc -l <"$OUT/failed") of $mine"
  cat "$OUT/failed"
  exit 1
fi
echo "all $mine passed"
if [ "$SHARD" -eq 1 ]; then
  cargo test -p reyvec-gpu --doc
fi
