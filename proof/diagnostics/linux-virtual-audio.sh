#!/usr/bin/env bash
set -euo pipefail
out=$1
mkdir -p "$out"
base=https://cloud-images.ubuntu.com/minimal/releases/resolute/release
image=ubuntu-26.04-minimal-cloudimg-amd64.img
(cd "$out"
 curl --fail --silent --show-error --location "$base/SHA256SUMS" -o SHA256SUMS
 curl --fail --silent --show-error --location "$base/$image" -o "$image"
 grep " [*]\?$image$" SHA256SUMS | sha256sum -c
)
ssh-keygen -q -t ed25519 -N '' -f "$out/identity"
printf '%s\n' 'instance-id: conduit-ci-audio' 'local-hostname: conduit-ci-audio' > "$out/meta-data"
{
  printf '%s\n' '#cloud-config' 'users:' '  - name: proof' '    groups: [audio]' '    sudo: ALL=(ALL) NOPASSWD:ALL' '    shell: /bin/bash' '    ssh_authorized_keys:'
  printf '      - %s\n' "$(cat "$out/identity.pub")"
} > "$out/user-data"
genisoimage -quiet -output "$out/seed.iso" -volid cidata -joliet -rock "$out/user-data" "$out/meta-data"
qemu-img create -q -f qcow2 -F qcow2 -b "$out/$image" "$out/overlay.qcow2"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
: > "$out/serial.log"
acceleration=(-machine q35,accel=tcg -cpu max)
if test -r /dev/kvm && test -w /dev/kvm; then
  acceleration=(-machine q35,accel=kvm -cpu host)
fi
qemu-system-x86_64 "${acceleration[@]}" -m 2048 -smp 4 -display none \
  -serial "file:$out/serial.log" -monitor none \
  -drive "file=$out/overlay.qcow2,if=virtio,format=qcow2" \
  -drive "file=$out/seed.iso,if=virtio,format=raw,readonly=on" \
  -netdev "user,id=net,hostfwd=tcp:127.0.0.1:$port-:22" -device virtio-net-pci,netdev=net \
  -audiodev "wav,id=audio,path=$out/virtual-speaker.wav" -device ich9-intel-hda \
  -device hda-output,audiodev=audio &
guest=$!
trap 'kill "$guest" 2>/dev/null || true; wait "$guest" || true' EXIT
for attempt in {1..100}; do
  kill -0 "$guest"
  tr -d '\r' < "$out/serial.log" | awk -v host="[127.0.0.1]:$port" '$1=="ssh-ed25519" && $3=="root@conduit-ci-audio" {print host,$1,$2}' > "$out/known_hosts"
  test ! -s "$out/known_hosts" || break
  sleep 2
done
test -s "$out/known_hosts"
ssh_args=(-p "$port" -i "$out/identity" -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o "UserKnownHostsFile=$out/known_hosts" -o BatchMode=yes -o ConnectTimeout=10)
ssh "${ssh_args[@]}" proof@127.0.0.1 '
  set -eu
  sudo -n cloud-init status --wait
  sudo -n apt-get update -o Acquire::Languages=none
  sudo -n apt-get install -y --no-install-recommends alsa-utils
  if ! modinfo snd_hda_intel >/dev/null 2>&1; then
    sudo -n apt-get install -y --no-install-recommends "linux-modules-$(uname -r)"
  fi
  sudo -n modprobe snd_hda_intel
  aplay -l
  amixer contents
  amixer -c Intel sset Master 70% unmute
  amixer -c Intel sget Master
  card=$(aplay -l | sed -n "s/^card [0-9][0-9]*: \([^ ]*\).*device \([0-9][0-9]*\):.*/\1,\2/p" | head -1)
  test -n "$card"
  python3 -c "import math, struct, sys; sys.stdout.buffer.write(b\"\".join(struct.pack(\"<hh\", sample, sample) for sample in (round(12000 * math.sin(2 * math.pi * 440 * frame / 48000)) for frame in range(96000))))" |
    /usr/bin/aplay --quiet --file-type=raw --format=S16_LE --rate=48000 --channels=2 \
      --period-size=256 --buffer-size=1024 --disable-resample --disable-channels \
      --disable-format --disable-softvol --fatal-errors --device "hw:$card"
'
kill -TERM "$guest"
wait "$guest" || true
trap - EXIT
python3 - "$out/virtual-speaker.wav" <<'PY'
import sys
import wave

with wave.open(sys.argv[1], 'rb') as capture:
    frames = capture.readframes(capture.getnframes())
assert frames and any(frames), 'Virtual sound device captured no audio'
print('Captured nonzero PCM bytes:', len(frames))
PY
