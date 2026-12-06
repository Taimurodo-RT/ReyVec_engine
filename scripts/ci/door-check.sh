#!/usr/bin/env bash
# CI check: a door between two sheets of one level (scenes/worlds/two-paths.rlevel).
# Holds the Right key until the hero walks into the door, expects the log line about
# entering the second sheet, takes an F12 snapshot there and expects no Vulkan
# validation errors. Prints the snapshot as base64 so it can be looked at.
# Usage: scripts/ci/door-check.sh <sandbox binary>
set -euo pipefail

BIN=$1
DIR="$(dirname "$BIN")/snapshots"
rm -rf "$DIR"
LOG=$(mktemp)
"$BIN" --validation --world-file scenes/worlds/two-paths.rlevel --seconds 40 >"$LOG" 2>&1 &
pid=$!
win=""
for _ in $(seq 1 50); do
  win=$(xdotool search --name ReyVec 2>/dev/null | head -1 || true)
  [ -n "$win" ] && break
  sleep 0.1
done
if [ -z "$win" ]; then
  echo "window did not appear"
  cat "$LOG"
  exit 1
fi
for _ in $(seq 1 600); do
  grep -aq "Окно открыто" "$LOG" && break
  sleep 0.1
done
if ! grep -aq "Окно открыто" "$LOG"; then
  echo "window did not open within 60 s"
  cat "$LOG"
  exit 1
fi
sleep 2
xdotool windowfocus "$win" 2>/dev/null || true
xdotool key F1
sleep 0.3
# The hero starts 1.9 units left of the door and runs 1.6 units a second. A step of the
# volume lies on the way: keep jumping.
xdotool keydown Right
entered=0
for _ in $(seq 1 50); do
  if grep -aq "герой входит на лист" "$LOG"; then
    entered=1
    break
  fi
  xdotool key space
  sleep 0.3
done
xdotool keyup Right
if [ "$entered" -ne 1 ]; then
  echo "the hero did not enter the second sheet within 15 s"
  kill "$pid" 2>/dev/null || true
  tail -40 "$LOG"
  exit 1
fi
# Let the new sheet load and a few frames pass, then take the snapshot.
sleep 4
xdotool key F12
sleep 3
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true
if grep -aq "Validation Error" "$LOG"; then
  echo "Vulkan validation errors"
  grep -a "Validation Error" "$LOG" | head -5
  exit 1
fi
if grep -aq "Файл сцены не принят\|Провод через границу" "$LOG"; then
  echo "the second sheet did not load cleanly"
  grep -a "Файл сцены не принят\|Провод через границу" "$LOG" | head -5
  exit 1
fi
mapfile -t shots < <(ls "$DIR"/*.png 2>/dev/null)
if [ "${#shots[@]}" -lt 1 ]; then
  echo "expected a snapshot in $DIR"
  tail -40 "$LOG"
  exit 1
fi
grep -a "герой входит на лист" "$LOG" | head -2
echo "--- PNG door ---"
base64 -w 4000 "${shots[0]}"
echo "--- конец PNG ---"
echo "OK: ${shots[0]}"
