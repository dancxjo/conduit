#!/usr/bin/env bash
set -euo pipefail
product=$1
state=$2
evidence=$3
mkdir -p "$evidence"
printf 'quit\n' |
    "$product" body birth --screen-free --state-dir "$state" > "$evidence/crib-inventory.txt"

candidate_action() {
    local label=$1
    awk -v prefix="$label has property boolean-change-action: identity " '
        index($0, prefix) == 1 { result = substr($0, length(prefix) + 1); matches++ }
        END { if (matches == 1 && result ~ /^creche\.plot\.[0-9]+\.$/) {
            sub(/\.$/, "", result); print result
        } else { exit 1 } }
    ' "$evidence/crib-inventory.txt"
}
ambient=$(candidate_action 'Ambient Home')
patchbay=$(candidate_action 'Patchbay')
alarm=$(candidate_action 'One-shot spoken alarm')
printf '%s\n'     'focus creche.name' 'edit value Installed spoken alarm proof' activate     "focus $ambient" 'edit value true' activate     "focus $patchbay" 'edit value true' activate     "focus $alarm" 'edit value true' activate     'focus creche.birth' activate quit |
    "$product" body birth --screen-free --state-dir "$state" > "$evidence/birth.txt"
"$product" body face --state-dir "$state" --json > "$evidence/born.json"
jq -e '.face.basis.body_id | strings | length > 0' "$evidence/born.json" > /dev/null
