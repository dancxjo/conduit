#!/usr/bin/env bash
set -euo pipefail
source_sha=$1
scenario=$2
work=$HOME/released
bundle=$work/install-bundle
evidence=$work/evidence
state=$work/state
mkdir -p "$evidence"
test ! -e "$state"
python3 "$work/verify-bundle.py" "$bundle" "$source_sha" > "$evidence/bundle.txt"
sh "$bundle/install-linux-x86_64.sh" --state-dir "$state" --no-start
product=$(jq -er .product_executable "$state/installation.json")
cmp "$product" "$bundle/conduit-linux-x86_64"
"$product" host service configure "$bundle/linux-ambient-photo.host.conduit" \
  --image "$bundle/linux-ambient-photo.image.json" --state-dir "$state"
"$product" host service run --state-dir "$state" > "$evidence/service.log" 2>&1 &
owner=$!
trap 'kill "$owner" 2>/dev/null || true; wait "$owner" || true' EXIT
for attempt in {1..240}; do
  test ! -s "$state/runtime.json" || break
  kill -0 "$owner"
  sleep 1
done
test -s "$state/runtime.json"
bash "$work/select-residents.sh" "$product" "$state" "$evidence"
engine=$(realpath /usr/lib/x86_64-linux-gnu/libespeak-ng.so.1)
data=/usr/lib/x86_64-linux-gnu/espeak-ng-data
"$work/xtask" make host declare-speech-language \
  --executable /usr/bin/espeak-ng --engine "$engine" --data "$data" \
  --voice en-us --language language/english --output "$work/coverage.native"
card=$(aplay -l | awk '/^card [0-9]+:/ && !found {print $3; found=1}')
device=$(aplay -l | sed -n 's/^card [0-9][0-9]*: .* device \([0-9][0-9]*\):.*/\1/p' | sed -n '1p')
test -n "$card" && test -n "$device"
amixer -c "$card" sset Master 100% unmute > "$evidence/mixer.txt"
python3 "$work/replay.py" "$product" "$state" "$work/coverage.native" "$engine" \
  /usr/lib/x86_64-linux-gnu/espeak-ng-data "$card" "$device" "$evidence" "$scenario"
if test "$scenario" = focused; then
  python3 "$work/verify-replay.py" "$evidence/interrupted.txt" "$evidence/passive.txt" \
  "$evidence/repeated.txt" "$(cat "$evidence/focus-label.txt")" > "$evidence/alarm.json"
fi
