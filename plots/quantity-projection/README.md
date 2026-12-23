# Quantity projection through an ordinary numerical Fore

The authored Plot applies `math/near(limit = 0.01m)` to at most 64 Quantity
Values. Each input is a canonical Quantity, and each output carries a verified
NearQuantity receipt tied to that exact input and the declared physical limit.

From the repository root:

```sh
printf '0.3m\n1.7m\n' | conduit run plots/quantity-projection/main.conduit
```

The stdin Fore prints one JSON record per accepted result, including the selected
representation and its numeric value when binary32 is selected. Empty input
closes normally. A malformed Quantity, an incompatible physical dimension, or a
65th Value refuses instead of silently starting another Play. Add
`--report report.json` to retain the native Source/Plan/Body/Play and child Sign
report, or `--artifacts new-directory` for separate native artifacts.

One installed Std Host and one sealed Body execute the complete input stream.
The pure child numerical kernel is reused only after the preceding output is
accepted. Every invocation has a distinct child Play and retained mandatory
Sign evidence; all finite invocation reservations exist before Play.

This is a Quantity numerical product path. It does not load private neural
weights or claim FARGAN adoption.

With `--artifacts new-directory`, inspect the accepted prefix in a fresh process
using `conduit inspect new-directory/inputs.json`. The inventory contains the
canonical input and output bytes for each accepted pair. Inspection rechecks
the sealed Body Plan, parent and child Play identities, order, physical limit
and numerical receipts. A later rejected line can leave an accepted prefix.
Use the terminal report to determine how the Play ended. Keep the directory
private if the Source or input values are sensitive.

Each accepted pair also has a live projection report. To compare
the first report with its retained input, output, and sealed numerical policy,
run the following command.

```sh
conduit inspect new-directory/projection-0.cpe --inputs new-directory/inputs.json --invocation 0
```

Artifact capture reserves one 32 KiB frame per admitted invocation before Play.
The child stages the report with its output and transfers it at Step commit.
The writer publishes only accepted pairs after independently reproducing the
delivered NearQuantity and matching the entire committed frame byte for byte. The
inspector checks the input inventory and independently reconstructs the whole
frame. It uses the original producer allowance for each reconstruction and a
separate 32 KiB staging buffer. The comparison checks mathematical content.
Equal inputs under the same policy can have identical frames across Plays.
The inventory carries the Play identities. A standalone `conduit inspect` of
a CPE file checks framing only.

To cap replay, add `--replay-work N` to the paired inspection command. The
inspector reserves two numerical allowances per retained pair for certificate
verification and independent input conversion, then one sealed producer
allowance for the selected report. By default it reserves exactly that sum
and prints it as `reserved limb work`. A smaller cap refuses before checking
the pairs. A larger cap leaves the producer's original limits unchanged.
This budget covers numerical limb work. File framing, Plan validation,
preparation and staging have separate bounds.

For a separate physical tolerance, add `--consumer-limit 0.001m`. This applies
only to the selected invocation. The original report still uses the producer's
declared allowance. An exact result can satisfy a zero tolerance, but the
tolerance must have a compatible physical dimension and role.
