#!/usr/bin/env bash
set -euo pipefail
source_sha=$1
expected_digest=$2
work=$HOME/released
mkdir -p "$work/evidence"
cd "$work"
printf '%s  %s\n' "$expected_digest" hosted-linux.tar.gz | sha256sum -c
tar -xzf hosted-linux.tar.gz hosted-linux/install-bundle
bundle=$work/hosted-linux/install-bundle
test "$(jq -r .source_identity "$bundle/hosted-linux-x86_64.json")" = "$source_sha"
engine=$(realpath /usr/lib/x86_64-linux-gnu/libespeak-ng.so.1)
data=/usr/lib/x86_64-linux-gnu/espeak-ng-data
/usr/bin/espeak-ng --version > "$work/evidence/provider.txt"
printf 'Conduit speech provider preflight.\n' |
  /usr/bin/espeak-ng --stdout --stdin -b 1 -D -v en-us --path "${data%/*}" |
  python3 -c 'import sys; wav = sys.stdin.buffer.read(); assert wav[:4] == b"RIFF" and len(wav) > 44'
"$work/xtask" make host declare-speech-language \
  --executable /usr/bin/espeak-ng --engine "$engine" --data "$data" \
  --voice en-us --language language/english --output "$work/coverage.native"
state=$work/state
sh "$bundle/install-linux-x86_64.sh" --state-dir "$state" --no-start
product=$(jq -r .product_executable "$state/installation.json")
"$product" host service configure "$bundle/linux-ambient-photo.host.conduit" \
  --image "$bundle/linux-ambient-photo.image.json" --state-dir "$state"
"$product" host service run --state-dir "$state" > "$work/evidence/service.log" 2>&1 &
owner=$!
trap 'kill "$owner" 2>/dev/null || true; wait "$owner" || true' EXIT
for attempt in {1..240}; do
  test ! -s "$state/runtime.json" || break
  kill -0 "$owner"
  sleep 1
done
if ! test -s "$state/runtime.json"; then
  echo "Installed owner did not become ready within 240 seconds" >&2
  tail -40 "$work/evidence/service.log" >&2
  exit 1
fi
printf '%s\n' 'focus creche.name' 'edit value Released spoken Ambient' activate \
  'focus creche.plot.2' 'edit value true' activate \
  'focus creche.plot.3' 'edit value true' activate \
  'focus creche.birth' activate quit |
  "$product" body birth --screen-free --state-dir "$state" > "$work/evidence/birth.txt"
"$product" body start --state-dir "$state" --maximum-millis 600000 > "$work/evidence/start.txt"
for attempt in {1..30}; do
  "$product" body face --state-dir "$state" --json > "$work/evidence/initial.json"
  if jq -e 'any(.face.subjects[]; .identity|endswith("/wallpaper/image"))' "$work/evidence/initial.json" >/dev/null; then break; fi
  sleep 1
done
jq -e 'any(.face.subjects[]; .identity|endswith("/wallpaper/image"))' "$work/evidence/initial.json" >/dev/null
card=$(aplay -l | awk '/^card [0-9]+:/ {print $3; exit}')
device=$(aplay -l | sed -n 's/^card [0-9][0-9]*: .* device \([0-9][0-9]*\):.*/\1/p' | head -1)
test -n "$card" && test -n "$device"
python3 "$work/replay.py" "$product" "$state" "$work/coverage.native" "$engine" \
  "$data" "$card" "$device" "$work/evidence"
