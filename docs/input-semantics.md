# Portable keyboard semantics

`input/keymap` revision `conduit.input/keymap@3` accepts an authored, typed
`KeymapLayout` value. Omitting `layout` selects US International with AltGr dead
keys. The mappings and composition exceptions are owned by
[`keymap-layouts.conduit`](../semantics/human/keymap-layouts.conduit); the portable
interpreter is [`PreparedKeymap`](../semantics/human/src/keymap_layout.rs).

## Ordinary text editing

[Memory Lantern](../plots/memory-lantern/main.conduit) joins at committed text
edits. Its `face/edit-document("Message")` consumes a `TextDocument` and
proposes the next revision. Ordinary `keep TextDocument(…) <= 512B for life`
owns the value. Changing the duration to `for this play` selects transient
State without changing the editor. The [predecessor](../plots/memory-lantern/play.conduit)
uses the separate `face/editor` and `text/edit-document` contracts.

The browser selects residence from the checked duration. The same editor
can propose revisions under any of these lifetimes.

| KEEP duration | What the browser retains |
| --- | --- |
| Omitted or `for this step` | The candidate until its output is committed to the Cords. The cell then drops the candidate. |
| `for this play` | The current value across Steps of this Play. |
| `for this wake` | The current value across replacement Plays of the same Wake on this runtime. |
| `for this boot` | The current value through Lull and subsequent Wakes on this Host Boot. |
| `for this body` or `for life` | The committed value across browser restarts in the same application storage. |

The browser reserves up to four volatile Wake and Boot cells per runtime,
each bounded to 4096 bytes. The Body, checked Plot and Gear identify a cell
within its scope. A failed preparation leaves the existing owner intact.
An accepted replacement fences the old writer. A new Boot starts with an
empty volatile table. No cross-Host handoff is implied.

For Body duration the browser reserves a logical slot at admission. Before the first Current,
recovery claims the fully padded record in IndexedDB. This checks available
space at activation and cannot guarantee future browser quota or prevent
eviction. A stale writer or failed transaction cannot announce a new Current.
Cancellation before dispatch prevents publication. After dispatch the transaction
determines the outcome, even if the caller retires. A new Boot recovers the
last committed value when an acknowledgement is lost.

The browser Back uses a real
textarea, including browser selection and operating-system text input. It does
not translate ordinary typing through the authored physical keymap.

Each edit names a base revision, a half-open replacement range in **Unicode
scalar offsets**, and inserted UTF-8 bytes. Empty ranges insert; empty inserted
text deletes. Revisions, ranges, UTF-8 and the configured byte capacity are
checked before any mutation. Text is not normalized implicitly. Grapheme
navigation remains input policy. An explicit initialized-state law declares the empty revision-zero document
and the delayed update port. The planner checks that boundary and includes the
initial bytes and finite contract in Plan identity; an arbitrary retained-state
kind cannot bypass startup-cycle refusal. The document limit is 256 UTF-8 bytes; canonical
forms add an eight-byte document revision or a sixteen-byte edit header.

The DOM holds provisional composition only. A committed edit crosses the exact
planned Host Call, then the DOM returns to the last authoritative snapshot while
awaiting the next document. An acknowledgment restores the selection if the
accepted text and successor revision agree. While the textarea is read-only,
ordinary printable keys and Enter can form one bounded provisional insertion.
The editor submits it against that exact successor only. A different result
or focus loss discards the insertion. Focus loss cancels unfinished composition. Cancellation
removes listeners and the control. Stale, malformed and over-capacity proposals
refuse without changing authoritative text; runtime refusal currently terminates
the Play with an explicit failure rather than silently retrying an edit.

The [physical keyboard laboratory](../plots/memory-lantern/keyboard-laboratory.conduit)
retains the six-layout selector and explicit keyboard → keymap → text editor
pipeline. Native ConduitOS uses the
[keyboard-only route](../plots/memory-lantern/keyboard-only.conduit), whose physical
fragments commit through the same retained replacement operation. Its native
Mask presents authoritative Face document text with a focus border and end
caret. The caret is presentation geometry and never document content. The
physical route remains an append/backspace editor; it does not claim arbitrary
native cursor navigation or IME support.

Deterministic contracts and scheduler tests enter through
`cargo xtask check input-semantics`. Browser, QEMU, physical-device and human
input remain separate proof classes; scripted composition events alone do not
prove a native operating-system IME.

## Author layouts in Conduitese

Local immutable values compose reusable layers. Later layers override earlier
bindings with exactly the same physical `usage`, `shift`, and `altgr` fields.
An explicit `none(empty)` binding suppresses that combination. Unbound
combinations produce no text; they do not fall back to another modifier level.

```conduit
plot memory_lantern_layered {
    base = [{ usage: 4, shift: false, altgr: false, action: text("a") }]
    overlay = [{ usage: 4, shift: false, altgr: false, action: text("λ") }]
    layout = { layers: [base, overlay], compositions: [] }
    keyboard: input/keyboard
    keymap: input/keymap(layout = layout)
    message: text/edit(maximum-bytes = 256)
    show: face/text("Layered message")

    keyboard.key >> keymap.key
    keymap.text >> message.fragment
    message.current >> show.text
}
```

This intentionally small layout maps physical A to `λ`. The complete runnable
example is [`layered.conduit`](../plots/memory-lantern/layered.conduit).
A layout is a value, so a reusable Plot can accept `layout: KeymapLayout` and
forward it to `input/keymap(layout = layout)`.

The source schema defines `KeymapBinding`, `KeymapLayer`, `KeymapLayout`, and
`KeymapComposition`. Each binding selects one action:

| Action | Meaning |
|---|---|
| `none(empty)` | Produce no text and preserve pending dead keys. |
| `text("λ")` | Emit the authored UTF-8 text. |
| `caps_text({ ordinary: "é", locked: "É" })` | Explicit text for CapsLock off/on, retaining this binding’s Shift level. |
| `caps_lock(empty)` | Toggle the interpreter’s CapsLock state. |
| `num_lock(empty)` | Toggle the interpreter’s NumLock state. |
| `keypad("1")` | Emit text when NumLock and Shift select numeric keypad mode. |
| `dead({ spacing: "´", combining: 769 })` | Retain a spacing scalar and a Unicode combining scalar. |

Layouts contain one to four layers, each with at most 128 bindings, and at most
64 composition exceptions. Text actions contain at most eight UTF-8 bytes; a
dead key's spacing form is one scalar occupying at most four bytes. Unicode
scalars exclude surrogates and values above U+10FFFF. Preparation validates the
finite value before interpreting events. Each exception names `combining`,
`base`, and `result` Unicode scalars; later matching exceptions take precedence.

## Saved language selection in the physical keyboard laboratory

[The keyboard laboratory](../plots/memory-lantern/keyboard-laboratory.conduit) authors a six-option
`input/saved-choice` with stable identities for US International, US, UK,
German, French, and Spanish. Its `chosen` current value connects directly to
`keymap.selection`. The keymap prepares the source-defined `choices` registry
before Play and switches among those exact typed layouts without rebuilding the
message editor. A new layout clears pending dead keys; selecting the same layout
preserves an unfinished composition.

The browser presents this primitive through the ordinary semantic named-select
renderer. It restores the preference before interpreting the first key and saves
each change automatically. “Saved in this browser” follows the confirmed storage
transaction; reopening restores that choice. Missing storage, a failed write,
a malformed saved record, and an unknown identity remain refusals. This is
browser-local persistence, subject to the browser's storage retention policy.

The selector's label, options, default, and preference identity are Conduitese
values. The browser adapter supplies presentation and durable storage. The
[keyboard-only companion](../plots/memory-lantern/keyboard-only.conduit) remains
available for Hosts without a saved-choice implementation.

## Default US International with AltGr dead keys

The reference is XKeyboardConfig's
[`us(altgr-intl)`](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config/-/blob/master/symbols/us),
which extends `us(intl)`. It keeps ordinary ASCII punctuation literal and places
dead keys on Right Alt. The checked Conduitese source holds all four levels:
plain, Shift, AltGr, and AltGr+Shift. Left and right Shift select the same level.
A third authored layer defines lock and numeric keypad behavior; the independent
plain US layout has its ASCII layer and the same keypad/lock layer. Its ISO extra
key follows XKB `pc105`: `<`, `>`, `|`, and `¦` across the four levels.

| Physical key | Plain | Shift | AltGr | AltGr+Shift |
|---|---|---|---|---|
| Grave | `` ` `` | `~` | dead grave | dead tilde |
| 1 | 1 | ! | ¹ | ¡ |
| 2 | 2 | @ | ² | dead double acute |
| 3 | 3 | # | ³ | dead macron |
| 4 | 4 | $ | ¤ | £ |
| 5 | 5 | % | € | dead cedilla |
| 6 | 6 | ^ | dead circumflex | ¼ |
| 7 | 7 | & | dead horn | ½ |
| 8 | 8 | * | dead ogonek | ¾ |
| 9 | 9 | ( | ‘ | dead breve |
| 0 | 0 | ) | ’ | dead ring above |
| Minus | - | _ | ¥ | dead dot below |
| Equal | = | + | × | ÷ |
| Q | q | Q | ä | Ä |
| W | w | W | å | Å |
| E | e | E | é | É |
| R | r | R | ë | Ë |
| T | t | T | þ | Þ |
| Y | y | Y | ü | Ü |
| U | u | U | ú | Ú |
| I | i | I | í | Í |
| O | o | O | ó | Ó |
| P | p | P | ö | Ö |
| Left bracket | [ | { | « | “ |
| Right bracket | ] | } | » | ” |
| A | a | A | á | Á |
| S | s | S | ß | § |
| D | d | D | ð | Ð |
| F | f | F | f | F |
| G | g | G | g | G |
| H | h | H | h | H |
| J | j | J | ï | Ï |
| K | k | K | œ | Œ |
| L | l | L | ø | Ø |
| Semicolon | ; | : | ¶ | ° |
| Apostrophe | ' | " | dead acute | dead diaeresis |
| Z | z | Z | æ | Æ |
| X | x | X | œ | Œ |
| C | c | C | © | ¢ |
| V | v | V | ® | ™ |
| B | b | B | · | dead stroke |
| N | n | N | ñ | Ñ |
| M | m | M | µ | ± |
| Comma | , | < | ç | Ç |
| Period | . | > | dead dot above | dead caron |
| Slash | / | ? | ¿ | dead hook above |
| Backslash | `\` | &#124; | ¬ | ¦ |
| ISO extra key | `\` | &#124; | `\` | &#124; |

Enter emits newline, Backspace emits U+0008, and Space emits a space on all four
levels. Tab emits no text. CapsLock and NumLock begin off. CapsLock reverses
Shift only for authored text pairs that differ solely by single-character case,
including AltGr accented letters; symbols and non-case pairs such as `ß`/`§`
stay on their authored level. Explicit `caps_text` actions handle native
exceptions: French unshifted `é`, `è`, `ç`, `à`, and `ù` become uppercase under
CapsLock while their shifted digits and `%` remain unchanged; German `ß`
becomes `ẞ` while Shift still emits `?`. NumLock selects keypad digits and decimal point;
Shift reverses that selection. When numeric mode is off, those keys emit no
text, leaving navigation to a separate semantic consumer. Keypad `/`, `*`, `-`,
`+`, Enter, and `=` emit their text regardless of NumLock or Shift. These
authored keypad bindings are available with and without AltGr. Lock key release
events do not toggle their state. Navigation, function keys, unmapped keys,
modifier-only events, and releases produce no text.

The seventeen dead-key families are grave, tilde, acute, diaeresis, circumflex,
horn, ogonek, double acute, macron, cedilla, breve, ring above, dot below, dot
above, caron, hook above, and stroke. Unicode canonical normalization supplies
composition; the authored exceptions cover stroke letters and symbols that
have no canonical composition, including `ø`, `ł`, `đ`, and `≠`.

Dead keys stack up to four distinct combining marks. For example,
AltGr+7, AltGr+Apostrophe, O produces `ớ`; changing the final key to Shift+O
produces `Ớ`. Marks are canonically ordered, including when entered in the
opposite order. Applying a mark to an already accented base also preserves its
canonical decomposition.

Space emits the pending spacing forms. Repeating a pending mark emits all
pending spacing forms and clears them. A fifth mark emits the four pending
spacing forms and starts a new prefix with the fifth. Escape cancels the prefix.
Backspace cancels a pending prefix without deleting editor text; otherwise it
emits U+0008 for the editor. An unsupported single dead-key combination emits
the spacing form followed by the original text. Stacked combinations retain
uncomposed marks in canonically ordered Unicode text. Each application emits
at most 48 UTF-8 bytes and retains no editor buffer.

Either Control, Left Alt, or either GUI modifier suppresses text and preserves
pending marks. Release and modifier-only events also preserve the prefix.
Closing or resetting the interpreter clears pending state. The default has no
GUI Compose or hexadecimal Unicode-entry mode. The explicit historical
`ConduitIntlKeymap` library retains its separate legacy behavior.

## Editor insertion point

The physical keyboard laboratory opts into `face/text("Message", insertion-caret = true)`. The default Memory Lantern uses `face/edit-document`, whose browser Back delegates caret and selection to the textarea.
`face/text` semantic revision `conduit.std/face-text@2` includes this Boolean as a semantic declaration that insertion occurs at the end of the
current text. The editor emits its initial empty Current before any key input,
so the insertion point can be presented immediately. The bounded `text/edit` operation appends text and removes the last
scalar on Backspace; it does not implement arbitrary-position navigation or
selection. The cue does not add characters to the message or its saved value.
Browser manifestation carries `insertion_caret: true` separately from text.

Caret paint, blink, transitions, typography, and decoration belong to browser
Look/style realization. They do not grant editing actions or alter Face text.
The reusable cue inherits its surrounding Look. The browser example's host
container explicitly selects the warm treatment with `data-memory-lantern-look`;
enabling a caret on another text Face does not select that panel or palette.
This cue uses the existing configuration grammar; it introduces no new Look DSL.
The configuration defaults to false for ordinary text Faces. A presenter that
cannot realize this requested insertion cue must refuse it explicitly; native
serial-only text presentation accepts the default and refuses the opt-in.

The native graphical Mask realizes the active physical editor's immutable Face
document with its own focus outline and end caret. This does not widen the
serial-only `face/text` Back's contract. The native route still uses the authored
default keymap and does not implement the laboratory's saved-choice control.
Native layout and focus work is tracked in
[#5357](https://github.com/dancxjo/conduit/issues/5357), and shared visual Look
migration in [#5627](https://github.com/dancxjo/conduit/issues/5627). Browser CSS
is a host realization, not a stylesheet to execute in ConduitOS.

## Language presets

Six authored presets are available: US International with AltGr dead keys,
plain US, UK, German, French AZERTY, and Spanish. Their identities, labels, and
source definitions are declared in `input/keymap-presets` as typed Conduitese
descriptors. Build preparation resolves those descriptors into `KeymapChoices`: a
finite sequence of `{ identity, label, layout }` values, with each layout retained
as its actual typed value. The latter four follow the
installed XKeyboardConfig basic variants, including their inherited Latin
levels and native dead keys. Their complete four-level tables live alongside
the default in `keymap-layouts.conduit`; each has the shared authored lock and
keypad policy. German uses a comma for the numeric keypad decimal key.

| Preset | Physical-position examples |
|---|---|
| UK | Shift+2 → `"`, Shift+3 → `£`, Shift+Apostrophe → `@`. |
| German | Physical Y → `z`, Z → `y`, brackets/semicolon/apostrophe → `ü`/`ö`/`ä`. |
| French AZERTY | Physical Q/W/A/Z → `a`/`z`/`q`/`w`; unshifted 2 → `é`, Shift+2 → `2`. |
| Spanish | Semicolon → `ñ`, Backslash → `ç`, Equal → `¡`, Shift+Equal → `¿`. |

The source references are XKeyboardConfig's
[UK](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config/-/blob/master/symbols/gb),
[German](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config/-/blob/master/symbols/de),
[French](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config/-/blob/master/symbols/fr),
and [Spanish](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config/-/blob/master/symbols/es)
`basic` variants. Their additional dead keys use the same generic composition
engine; German also exposes a macron-below dead key.

## Platform event seams

Platforms supply physical key usages and exact left/right modifier after-state
through `input/key-event@1`. They do not supply localized text to this map.
Browser keyboard codes, USB usages, toolkit events, and operating-system locale
remain adapter facts. Browser AltGraph handling normalizes its platform modifier
representation at that seam; the authored layout uses the same Right Alt bit
on every target. Unknown codes, duplicate presses, unmatched releases, focus
loss, queue pressure, cancellation, and closure remain distinct.

## Chords and typed fan-out

`input/chord@1` contains a modifier snapshot, portable key usage, `Triggered`
phase, and canonical chord ID. `input/chords` uses the `conduit-core` map:

| Combination | Canonical ID |
|---|---|
| Ctrl+G | `chord/cancel-or-escape` |
| Ctrl+L | `chord/clear-or-refresh` |
| Ctrl+R | `chord/repeat-or-replan` |
| LeftAlt+P | `chord/palette` |
| LeftAlt+I | `chord/inspect` |
| LeftMeta+P | `chord/plan` |
| LeftMeta+Space | `chord/command` |
| LeftMeta+Enter | `chord/activate` |

Left/right modifier identity remains encoded. Right Alt and Right Meta are not
chord namespaces in this map. Chord IDs are semantic hints; the interpreter
executes no product action.

`input/key-tee` delivers each key value atomically to `text-keys` and
`chord-keys`, or waits under pressure. It does not implicitly drop or broadcast
values. The keymap and chord operations each admit at most sixteen input actions
and one in-flight Host Call per gear.

Native Observatory JSON exports retain the complete typed Offer and Plan under a
2 MiB encoded-output bound; larger snapshots refuse export explicitly. This
preparation/export retention budget is separate from connection storage and uses
the boot arena. Published native product and ordinary keyboard proof profiles
explicitly admit a 32 MiB preparation heap, independently of their 8 MiB static
budget. After eliminating whole-tree copies, the IA32 emulator product measured
18,295,616 bytes at peak and 117,440 bytes live after preparation under both UEFI
and legacy BIOS; 8 MiB and 16 MiB diagnostic heaps exhausted their finite arenas.
These are emulator measurements, not physical-device proof or a guarantee that
all maximum-size authored configurations fit. The six-layout keyboard proof
snapshot is approximately 1.3 MB; canonical layout values remain
bounded by the shared 256 KiB Structured carrier limit and the authored registry
admits at most eight choices.

Complete typed defaults are retained in Host contracts and selected Plans. Standard
Host rendezvous frames (including the browser peer), durable admission documents,
candidate Host advertisements, and local owner Mask route seals admit at most
2 MiB of encoded data; larger values refuse explicitly. Workbench execution
proposals have a 2 MiB bound, planning disclosures have a 1 MiB bound, and browser
Body start reserves 2 MiB plus 64 KiB for framing and observations. Remote
fragment start has a separate 1 MiB bound. These preparation/control bounds do
not increase ordinary data-Line limits, ordinary completion limits, or the
256 KiB Structured value carrier.
