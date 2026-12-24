#!/usr/bin/env bash
# Standalone diagnostic only. The production linker assertions remain intact.
set -euo pipefail
source_sha=${1:?exact source required}
work=${2:?fresh absolute output required}
[[ $work = /* && ! -e $work ]]
[[ $(git rev-parse HEAD) = "$source_sha" && -z $(git status --porcelain) ]]
root=$(git rev-parse --show-toplevel)
tree=$(git rev-parse HEAD^{tree})
mkdir -p "$work/diagnostic"
output="$work/diagnostic"
flags=(-C relocation-model=static -C code-model=kernel -C panic=abort --cfg 'curve25519_dalek_backend="serial"')
# Fail closed on drift from the independent production application builder.
python3 - "$root/targets/conduitos/build/application_image.rs" "${flags[@]}" <<'PY'
import json, pathlib, re, sys
source = pathlib.Path(sys.argv[1]).read_text()
match = re.search(r"let flags = \[(.*?)\];", source, re.S)
assert match is not None, "canonical application flags missing"
assert [json.loads(s) for s in re.findall(r'"(?:[^"\\]|\\.)*"', match.group(1))] == sys.argv[2:], "canonical application flags differ"
PY
flags+=(-C "link-arg=-Map=$output/application.map")
printf -v encoded '%s\x1f' "${flags[@]}"
export CARGO_ENCODED_RUSTFLAGS=${encoded%$'\x1f'}
unset RUSTFLAGS
command=(cargo build --locked --release --manifest-path "$root/targets/conduitos/application-service/Cargo.toml" --target x86_64-unknown-none --target-dir "$work/target")
rustc --version > "$output/rustc.txt"
cargo --version > "$output/cargo.txt"
set +e
timeout --signal=TERM --kill-after=30s 55m "${command[@]}" 2>&1 | tee "$output/build.log"
statuses=("${PIPESTATUS[@]}")
set -e
python3 - "$output" "$source_sha" "$tree" "${statuses[0]}" "${statuses[1]}" "${command[@]}" <<'PY'
import hashlib, json, os, pathlib, sys
out = pathlib.Path(sys.argv[1]); source, tree, build, tee = sys.argv[2:6]
files = {}
for name in ("application.map", "build.log", "rustc.txt", "cargo.txt"):
    p = out / name
    if p.is_file():
        files[name] = {"sha256": hashlib.file_digest(p.open("rb"), "sha256").hexdigest(), "bytes": p.stat().st_size}
# Record the exact standalone ELF without staging it as a product artifact.
elf = out.parent / "target/x86_64-unknown-none/release/conduitos-application-service"
standalone_elf = None
if int(build) == 0 and elf.is_file():
    with elf.open("rb") as stream:
        standalone_elf = {"sha256": hashlib.file_digest(stream, "sha256").hexdigest(), "bytes": elf.stat().st_size}
(out / "receipt.json").write_text(json.dumps({
    "schema": "conduit.x86-application-link-diagnostic/v1", "scope": "Standalone application link only; ServiceImage private/RW validation, product admission and boot proof not performed",
    "source": source, "tree": tree, "run": os.environ.get("GITHUB_RUN_ID"), "attempt": os.environ.get("GITHUB_RUN_ATTEMPT"),
    "command": sys.argv[6:], "encoded_flags": os.environ["CARGO_ENCODED_RUSTFLAGS"].split("\x1f"),
    "build_exit": int(build), "tee_exit": int(tee), "files": files, "standalone_elf": standalone_elf,
}, indent=2) + "\n")
PY
# A missing map is not proof, and a refused link remains a failing job.
[[ ${statuses[1]} = 0 ]]
[[ ${statuses[0]} = 0 ]] || exit "${statuses[0]}"
[[ -s $output/application.map && -s $work/target/x86_64-unknown-none/release/conduitos-application-service ]]
