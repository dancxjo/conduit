# Numerical Conduitese

A calculation describes what a value means before a Host decides how to
represent or compute it. You can write a distance, a frequency or an angle
directly, retain its exact meaning, and ask for a bounded approximation only
where a consumer needs one. That distinction becomes especially useful for
audio, scientific observations, and motion.

Start with [Units and quantities](Units-and-quantities.md) for a shorter
introduction. The [language reference](Current-language-surface.md) owns
accepted syntax; [current product truth](https://dancxjo.github.io/conduit/current-product.html)
identifies released artifacts.

## How to read and run these examples

This chapter is a scoped tutorial reviewed against development evidence on
24 December 2026, not a new product acceptance report.

- **Existing development** means the linked example or contract is present in
  the reviewed adopted tree [3ef9655b](https://github.com/dancxjo/conduit/blob/3ef9655b0c68681d29e8995e487b665ae121558e/wiki/Units-and-quantities.md).
  A published binary can lag that tree.
- **Candidate** examples from [#7853](https://github.com/dancxjo/conduit/pull/7853)
  are pinned to [a78bb930](https://github.com/dancxjo/conduit/blob/a78bb930caff9d67d098672e5403b69e84f5a058/products/conduit/tests/fixtures/qualified_cancellation.conduit).
  [Candidate 51680410727](https://github.com/dancxjo/conduit/actions/runs/51680410727)
  passed; this is not a claim of protected Integration, adoption or release.
- **Local proof** means the named exact branch and proof report exist, but
  integration is pending. **Planned** means an open acceptance requirement,
  not supported syntax or behavior.

Use the source-matched product and [documented setup](../CONTRIBUTING.md#get-something-running).
The standalone source examples can be saved as `.conduit` files and checked
with `conduit check example.conduit` or expanded with
`conduit expand example.conduit`. Checking is not execution. A Plot with
an input Fore needs a caller; the examples labelled installed-Host proof
use the linked harness to provide that input and inspect actual deliveries.
They are not promised to be standalone CLI programs. The cancellation
example below has a real product CLI entrance.

## 1. Numbers and exact arithmetic

The ordinary expression layer calculates a bounded value per invocation.
Integer, decimal/fixed, exact mathematical and IEEE machine representations
have distinct laws. An IEEE operation can report exceptions; it does not
thereby establish an exact mathematical result. A finite representation
cannot silently redefine the mathematical domain.

For example, `distance / 1cm` is dimensionless when distance is compatible,
whereas adding a distance to a frequency is not physical arithmetic.
See [pure expressions and types](Conduitese-by-example.md) and the
[numerical contracts](https://github.com/dancxjo/conduit/blob/3ef9655b0c68681d29e8995e487b665ae121558e/semantics/catalog/numerical/types.conduit).
The exact scalar IR checkpoint [#6117](https://github.com/dancxjo/conduit/issues/6117)
records the accepted distinction between integer, fixed and IEEE semantics.

## 2. Dimensions, Units and Quantities

**Existing development.** A Unit is a checked descriptor; a Quantity is
a value with a Unit. Dimensions identify physical algebra, but nominal
families and geometric roles can impose further restrictions.

```conduit
plot beyond-reach (
    limit: Distance = 30cm
    >> distance: Distance
    beyond: Boolean >>
) = (. > limit)
```

For a 40cm input the expected answer is true, for 30cm false. Replacing
the default with 0.3m preserves the meaning; replacing it with 440Hz
refuses checking. This is the complete input-driven example in
[Units and quantities](Units-and-quantities.md#a-quantity-has-a-dimension).

A practical application is the Pocket Theremin, whose pitch law is
ordinary authored arithmetic:

```conduit
plot theremin-pitch (
    >> distance: Distance
    frequency: Frequency >>
) = (distance <= 0cm ? 1760Hz : distance >= 30cm ? 110Hz : 1760Hz - (distance / 1cm) * 55Hz)
```

| Hand distance | Pitch |
|---|---:|
| 0cm | 1760Hz |
| 10cm | 1210Hz |
| 20cm | 660Hz |
| 30cm | 110Hz |

The domain [Pocket Theremin Source](https://github.com/dancxjo/conduit/blob/3ef9655b0c68681d29e8995e487b665ae121558e/plots/pocket-theremin/main.conduit)
uses the retained frequency with an admitted audio cadence; the expression
alone does not claim physical playback. See the units tutorial for the
required catalog and the rest of the Plot.

## 3. Affine points and differences

**Existing development.** A temperature point and a temperature change
do not mean the same thing. A point-to-point conversion may have an offset;
a difference uses the scale alone. Subtracting compatible points yields a
difference. The [physical declaration guide](../docs/physical-declarations.md)
owns the checked example:

`21°C` is a temperature point; `TemperatureDelta(21, °C)` is explicitly
a difference. The expected difference between 30°C and 20°C is 10°C of
temperature change, not a new point at 10°C. Do not infer a Delta simply
from the consumer's expected Type. The [unit tutorial](Units-and-quantities.md)
contains the complete point/delta examples and the relevant conformance
links. [#6115](https://github.com/dancxjo/conduit/issues/6115) is the
qualified input-consuming coordinate proof, including affine-role refusal.

## 4. Symbolic expressions, roots and pi

**Existing development, scoped proofs.** A mathematical result can retain
an exact rational or an admitted symbolic denotation. A root or pi need
not be reduced to a machine float just because a downstream Back can use
one. For the exact root and bounded enclosed-result proofs see
[#6118](https://github.com/dancxjo/conduit/issues/6118) and
[#6112](https://github.com/dancxjo/conduit/issues/6112). Their acceptance
does not imply arbitrary symbolic algebra or unlimited simplification.

The next example demonstrates why the distinction matters.

## 5. Angles and trigonometry

**Candidate #7853, installed-Host proof.** The following excerpt is from the
[actual authored chain](https://github.com/dancxjo/conduit/blob/a78bb930caff9d67d098672e5403b69e84f5a058/targets/std/src/installed_std/coordinate_back_tests/chain.rs).
The complete Source is in the test; the harness selects the catalog,
supplies a trigger, funds the Fores, verifies the Plans and observes the
actual deliveries.

```conduit
plot quarter (
    >> trigger: MathematicalValue
    result: Quantity >>
) = (0.25turn)
```

The configured Gear and Cord fragment (inside the chain Plot):

```conduit
first: math/coordinates(request={unit:°})
second: math/coordinates-mathematical(request={unit:rad})
sine: math/sin-mathematical(request={unit:rad})
compare: math/near(limit=0.01°)
project: math/near-enclosed(limit=0.000001rad)

original.result >> first.value
first.result >> second.value
first.result >> compare.value
second.result >> sine.value
second.result >> project.value
```

| Stage | Result |
|---|---|
| Exact input | 0.25 turn |
| Degree coordinate | 90° |
| Radian coordinate | π/2 rad |
| Mathematical sine | 1 exactly |
| Separate binary32 projection | approximately 1.57079637 rad |

The installed test uses two distinct verified Plans of the same Source,
choosing exact-rational or binary32 for the degree consumer. The separate
radian projection has nonzero certified error. Coordinate evidence does
not silently change when the numerical representation changes. The
scoped sine Gear rejects an incompatible requested Unit and unsupported
nonrational canonical turns; it is not a claim of arbitrary exact trig.

### Cyclic and angular frequency

**Candidate #7853, installed-Host proof.** In the
[frequency chain](https://github.com/dancxjo/conduit/blob/a78bb930caff9d67d098672e5403b69e84f5a058/targets/std/src/installed_std/coordinate_back_tests/frequency.rs),
the authored rate is 0.5kHz. A deliberate family-changing law relates
Frequency to AngularFrequency: one full turn per cycle.

```conduit
canonical: math/cyclic-to-angular(request={unit:turn/s})
angular: math/cyclic-to-angular(request={unit:rad/s})
project: math/near-enclosed(limit=0.001rad/s)
```

500Hz becomes exactly 500turn/s, or 1000π rad/s. A concrete approximation
is separately admitted against its tolerance. A generic unit conversion
cannot silently retag Hz as rad/s. Reverse application, nominal impostors
and wrong target Units refuse. The proof retains independent transformation
evidence, rather than pretending this is an ordinary family-preserving
coordinate change.

## 6. Enclosures and numerical error

An exact mathematical answer, a selected numerical representation, a
certified error bound and a consumer's tolerance are four different things.
An enclosure establishes bounds on a value; its width is not automatically
a measurement's uncertainty. The [catalog types](https://github.com/dancxjo/conduit/blob/a78bb930caff9d67d098672e5403b69e84f5a058/semantics/catalog/numerical/types.conduit)
make these distinctions inspectable.

### Run the cancellation example

**Candidate #7853, actual product CLI proof.** Use the canonical
[qualified_cancellation.conduit](https://github.com/dancxjo/conduit/blob/a78bb930caff9d67d098672e5403b69e84f5a058/products/conduit/tests/fixtures/qualified_cancellation.conduit)
from the exact candidate checkout; it is read by
[the routed-artifact test](https://github.com/dancxjo/conduit/blob/a78bb930caff9d67d098672e5403b69e84f5a058/products/conduit/tests/routed_artifacts.rs).
Do not copy the test's Source into a second unrelated example file.

The core expression and consumer are:

```conduit
plot fold (
    >> value: Frequency near 0.001Hz
    result: Frequency near 0.2Hz <= 32768B >>
) = ((. + 10000000000000000Hz) - 10000000000000000Hz)

plot consumer (
    >> value: Frequency near computed 0.2Hz <= 32768B
    result: Text >>
) = (.maximum-error == 0 ? "exact" : "certified")
```

From the source-matched checkout, with its installed CLI and a fresh,
private artifact directory, the documented invocation mirrors the test:

```sh
conduit run products/conduit/tests/fixtures/qualified_cancellation.conduit \
  --artifacts ./cancellation-proof --routed-bytes 67108864
conduit inspect ./cancellation-proof/routes.json
```

Expected: the broad 0.2Hz consumer displays `certified`; the fresh
inspector reports verified qualified replay and binary64
`0000000000000000` (zero). Mathematically, the ordered expression on
exact 0.1Hz would yield 0.1Hz; the chosen binary64 computation loses the
small term. The proof also retains the actual binary32 incoming frame,
so its initial representation error is not silently ignored.

For the negative exercise copy the fixture to a separate file and change
only the consumer Fore from `near computed 0.2Hz` to
`near computed 0.01Hz`. Use a fresh artifact directory; the checked
consumer must refuse. The test also checks the exact-zero control,
input substitution, omitted evidence and older incompatible record
profiles. Do not treat a downstream display alone as proof of arithmetic.

Artifacts may contain routed values. Retain only necessary evidence,
protect it as appropriate, and do not commit generated captures.

## 7. Observation and uncertainty

**Local proof [#6126](https://github.com/dancxjo/conduit/issues/6126#issuecomment-8049024449).**
The declared observation composition starts with a distance of
0.3m ± 0.05m, applies a known gain of two and delivers 0.6m ± 0.10m.
The independent numerical projection error is checked separately.
The [exact observation harness](https://github.com/dancxjo/conduit/blob/0c29170e893fa6fb32db73ab65b9186b98a66ba9/products/conduit/tests/observation_uncertainty.rs)
also refuses foreign or altered observation declarations without normal
delivery. This is a fixed declared-input composition, not a physical sensor
calibration or general uncertainty propagation claim.

Observation uncertainty describes what is known about the measured
quantity. Numerical error describes what the representation or calculation
may have lost. Neither is automatically a probability distribution.
Correlation assumptions matter when composing uncertain observations.

## 8. Equality, ordering and indeterminacy

**Local proof [#6125](https://github.com/dancxjo/conduit/issues/6125#issuecomment-8047397544).**
With independently bounded values, disjoint intervals may prove difference;
two exact identical singleton values may prove equality; overlapping intervals
do not generally establish either. Explicit shared identity/correlation can
justify stronger conclusions when the checked law permits it.

As an explanatory exercise, compare [0.9, 1.1] with [1.2, 1.3] (disjoint)
and then with [1.05, 1.2] (overlap). A tolerance test can also straddle its
threshold; report indeterminacy rather than manufacture a Boolean success.
The local installed and product proofs exercise independent witnesses,
correlation, tight bounds, result pressure and one-byte-short refusal.
These illustrative intervals are not standalone Conduitese syntax.
The general selected-IEEE producer-to-comparator path remains unclaimed.

## 9. Vectors, matrices and tensors

The semantic tensor foundation [#2134](https://github.com/dancxjo/conduit/issues/2134)
describes finite shape, element representation and axes. Equal lengths alone
do not establish compatible spaces; axes, unit, role and provenance matter.
For instance, a velocity vector and a position vector may each have three
components without admitting addition as two positions.

Consult the [model tutorial](Creating-models.md) and #2134's proof for
existing scope. Typed affine displacements and trajectory indices are
tracked in [#7803](https://github.com/dancxjo/conduit/issues/7803);
further installed tensor consumer qualification is [#6131](https://github.com/dancxjo/conduit/issues/6131).
No arbitrary matrix DSL is proposed here.

## 10. Spatial transformations

**Planned qualification.** A frame change is not a unit change.
For a point p in frame B and a rigid transform from B to A,
the mathematical law is p_A = R p_B + t. A free vector uses R without
translation. Frame, time, calibration, direction, uncertainty and
numerical profile are part of the checked question.

The historical [spatial contract #150](https://github.com/dancxjo/conduit/issues/150)
is being reconciled in native qualifications
[#7829](https://github.com/dancxjo/conduit/issues/7829) through
[#7835](https://github.com/dancxjo/conduit/issues/7835). These cover
composition/inversion, finite time-indexed history, lookup and interpolation,
distributed observations and a sensor capstone. The equation is explanatory
mathematics, not a claim of current spatial Plot syntax. No ROS dependency.

## 11. Numerical demand and Planner selection

**Existing scoped admission; broader requirements planned.** The current
absolute-error request and independent receipts are a foundation, not a
complete precision/range/reproducibility vocabulary. In the cancellation
example the consumer checks the selected computation. It is not yet proof
that the general Planner chooses the best of all conceivable numerical
methods.

[#6127](https://github.com/dancxjo/conduit/issues/6127),
[#6128](https://github.com/dancxjo/conduit/issues/6128) and
[#6129](https://github.com/dancxjo/conduit/issues/6129) extend demand,
eligibility and substitution. Eligibility precedes cost comparison.
Incompatible precision, range or reproducibility must not be quietly
weakened to make a faster Back selectable. See
[Effects and realization](Effects-and-realization.md).

## 12. Performance and acceleration

**Planned broader qualification.** A faster implementation must preserve
the admitted meaning and evidence. Match source, workload and profile when
measuring preparation, execution, transfer, storage and contention.
A fused region or SIMD implementation is not automatically a speedup;
a GPU Back is conditional on a useful measured result.
See [#6122](https://github.com/dancxjo/conduit/issues/6122),
[#6092](https://github.com/dancxjo/conduit/issues/6092),
[#6100](https://github.com/dancxjo/conduit/issues/6100),
[#6133](https://github.com/dancxjo/conduit/issues/6133),
[#6103](https://github.com/dancxjo/conduit/issues/6103) and
[#6105](https://github.com/dancxjo/conduit/issues/6105).

## Example custody and next steps

The source links above are the initial example inventory, not a second test
suite. [#7859](https://github.com/dancxjo/conduit/issues/7859) owns the
remaining extraction of canonical fixtures, automated source-matched
example checks and editable accessible Tour lessons. The examples should
progress from checking to an actual run and independent inspection, with
positive and negative cases. Keep one source owner, not divergent copies
of the same example. Link a new capability only after its proof is known,
and use the current language reference and current product truth to distinguish
development from release. No new test run or stable release claim is made
by this documentation patch.
