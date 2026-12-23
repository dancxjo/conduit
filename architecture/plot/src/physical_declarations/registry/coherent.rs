//! A declared equality defines the link between independent reference systems.
//! Only linear basis factors participate. No implicit dimensional casts.
use super::*;
use crate::{BinaryOperator as Op, ExpressionSyntax as Expr, StartupCatalog};
use sha2::{Digest, Sha256};

const MAX_FACTORS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoherentUnitWitness {
    target: UnitDefinition,
    factors: Vec<(UnitDefinition, bool)>,
    identity: [u8; 32],
}

impl CoherentUnitWitness {
    pub fn identity(&self) -> [u8; 32] {
        self.identity
    }

    /// Ordered declared factors. True denotes a divisor.
    pub fn factors(&self) -> &[(UnitDefinition, bool)] {
        &self.factors
    }

    /// Prepare the exact multiplier once for a fixed factor and target tuple.
    /// No catalogue traversal or expression evaluation during repeated use.
    fn multiplier(
        &self,
        inputs: &[UnitDefinition],
        output: UnitDefinition,
    ) -> Option<DefinitionScalar> {
        if inputs.len() != self.factors.len() {
            return None;
        }
        let mut scale = relative(self.target, output)?;
        for (&actual, &(basis, divide)) in inputs.iter().zip(&self.factors) {
            let ratio = if divide {
                relative(basis, actual)
            } else {
                relative(actual, basis)
            }?;
            scale = scale.multiply(ratio).ok()?;
        }
        Some(scale)
    }
}

fn relative(a: UnitDefinition, b: UnitDefinition) -> Option<DefinitionScalar> {
    if a.family() != b.family()
        || a.reference_anchor() != b.reference_anchor()
        || a.declared_role() != b.declared_role()
    {
        return None;
    }
    let x = a.exact_scale().multiply_binary(a.binary_exponent()).ok()?;
    let y = b.exact_scale().multiply_binary(b.binary_exponent()).ok()?;
    x.multiply(DefinitionScalar::new(y.denominator, y.numerator, -y.decimal_exponent).ok()?)
        .ok()
}

/// Borrows the checked catalogue and exact Unit tuple for its entire lifetime.
/// Only the dimensionless coordinate can vary between applications.
#[derive(Debug)]
pub struct PreparedCoherentConversion<'a> {
    witness: &'a CoherentUnitWitness,
    inputs: &'a [UnitDefinition],
    output: UnitDefinition,
    scale: DefinitionScalar,
    source: crate::PhysicalUnitSourceOrigin,
}

impl PreparedCoherentConversion<'_> {
    pub fn source(&self) -> &crate::PhysicalUnitSourceOrigin {
        &self.source
    }
    pub fn witness(&self) -> &CoherentUnitWitness {
        self.witness
    }
    pub fn inputs(&self) -> &[UnitDefinition] {
        self.inputs
    }
    pub fn output(&self) -> UnitDefinition {
        self.output
    }
    pub fn convert(
        &self,
        coordinate: DefinitionScalar,
    ) -> core::result::Result<DefinitionScalar, conduit_core::PhysicalDefinitionRefusal> {
        self.scale.multiply(coordinate)
    }
}

impl StartupCatalog {
    /// Prepare only from exact catalogue members, including their anchors and roles.
    pub fn prepare_coherent_conversion<'a>(
        &'a self,
        declared_symbol: &str,
        inputs: &'a [UnitDefinition],
        output: UnitDefinition,
    ) -> Option<PreparedCoherentConversion<'a>> {
        let witness = self.coherent_unit(declared_symbol)?;
        if inputs.len() != witness.factors.len()
            || inputs
                .iter()
                .chain(core::iter::once(&output))
                .any(|unit| self.physical.units.get(unit.symbol()) != Some(unit))
        {
            return None;
        }
        Some(PreparedCoherentConversion {
            witness,
            inputs,
            output,
            scale: witness.multiplier(inputs, output)?,
            source: self.physical_unit_source(declared_symbol)?,
        })
    }

    pub fn coherent_unit(&self, declared_symbol: &str) -> Option<&CoherentUnitWitness> {
        self.physical.coherent.get(declared_symbol)
    }
}

pub(super) fn admit(
    catalog: &mut CheckedPhysicalCatalogue,
    units: &[UnitDeclarationSyntax],
) -> Result<()> {
    for unit in units {
        let Some(expr) = &unit.coherent else { continue };
        let target = catalog.units[&unit.symbol.text];
        if !matches!(unit.transform.reference, UnitReferenceSyntax::Origin(_))
            || target.declared_role() != QuantityRole::Linear
            || target.family().dimension().terms().len() < 2
        {
            return Err(refusal(
                expr.span(),
                "coherent target requires a derived linear origin",
            ));
        }
        let mut pending = alloc::vec![(expr, false)];
        let mut factors = Vec::new();
        let mut dimension = DimensionDefinition::DIMENSIONLESS;
        let mut hash = Sha256::new();
        hash.update(b"physical/coherent-unit@1");
        hash.update(target.identity());
        while let Some((node, divide)) = pending.pop() {
            match node {
                Expr::Binary {
                    operator,
                    left,
                    right,
                    ..
                } if matches!(operator, Op::Multiply | Op::Divide) => {
                    if factors.len() + pending.len() + 2 > MAX_FACTORS {
                        return Err(refusal(node.span(), "coherent relation exceeds 16 factors"));
                    }
                    pending.push((right, divide ^ (*operator == Op::Divide)));
                    pending.push((left, divide));
                }
                Expr::Atomic(name) => {
                    let basis = *catalog
                        .units
                        .get(&name.text)
                        .ok_or_else(|| refusal(name.span, "unknown coherent Unit"))?;
                    let dim = basis.family().dimension();
                    if basis.declared_role() != QuantityRole::Linear
                        || dim.terms().len() != 1
                        || dim.terms()[0].power != 1
                    {
                        return Err(refusal(name.span, "expected a linear basis Unit"));
                    }
                    if factors
                        .iter()
                        .any(|(previous, _): &(UnitDefinition, bool)| {
                            previous.family().dimension() == dim
                                && (previous.family() != basis.family()
                                    || previous.reference_anchor() != basis.reference_anchor())
                        })
                    {
                        return Err(refusal(
                            name.span,
                            "independent anchors for one coherent basis",
                        ));
                    }
                    dimension = if divide {
                        dimension.quotient(dim)
                    } else {
                        dimension.product(dim)
                    }
                    .map_err(|_| refusal(name.span, "coherent dimension exceeds bounds"))?;
                    hash.update([u8::from(divide)]);
                    hash.update(basis.identity());
                    factors.push((basis, divide));
                }
                _ => {
                    return Err(refusal(
                        node.span(),
                        "expected a product or quotient of Units",
                    ))
                }
            }
        }
        if target.family().dimension() != dimension {
            return Err(refusal(
                expr.span(),
                "coherent relation has the wrong dimension",
            ));
        }
        catalog.coherent.insert(
            unit.symbol.text.clone(),
            CoherentUnitWitness {
                target,
                factors,
                identity: hash.finalize().into(),
            },
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(source: &str) -> Result<CheckedPhysicalCatalogue> {
        let doc = crate::parse_syntax_document(source);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        let quantities = doc
            .types
            .iter()
            .map(|ty| {
                let crate::TypeDefinitionSyntax::Quantity(role) = &ty.definition else {
                    panic!()
                };
                (ty.name.clone(), role.clone())
            })
            .collect::<Vec<_>>();
        check_physical_declarations(&doc.dimensions, &doc.prefixes, &quantities, &doc.units)
    }

    const SOURCE: &str = conduit_core::BUILTIN_PHYSICAL_SOURCE;
    const LAW: &str = "kg * m * m / s / s";

    #[test]
    fn named_energy_requires_the_authored_equation() {
        let c = check(SOURCE).unwrap();
        let law = &c.coherent["J"];
        let u = &c.units;
        for (mass, output, exponent) in [("kg", "J", 0), ("g", "J", -3), ("g", "mJ", 0)] {
            let inputs = [u[mass], u["m"], u["m"], u["s"], u["s"]];
            let scale = law.multiplier(&inputs, u[output]).unwrap();
            assert!(scale.equivalent(DefinitionScalar::new(1, 1, exponent).unwrap()));
            for n in [1, 2, 7] {
                assert!(scale
                    .multiply(DefinitionScalar::new(n, 1, 0).unwrap())
                    .unwrap()
                    .equivalent(DefinitionScalar::new(n, 1, exponent).unwrap()));
            }
            assert!(law.multiplier(&inputs, u["N"]).is_none());
            assert!(law.multiplier(&inputs[..4], u[output]).is_none());
        }
        let changed = check(&SOURCE.replace(LAW, "g * m * m / s / s")).unwrap();
        assert_ne!(law.identity(), changed.coherent["J"].identity());
        let absent = check(&SOURCE.replace(", coherent: kg * m * m / s / s", "")).unwrap();
        assert!(absent.coherent.is_empty());
        assert_eq!(absent.units, c.units);
    }

    #[test]
    fn refuse_nonbasis_unknown_mismatched_and_excessive_relations() {
        for bad in [
            "J",
            "K * m",
            "unknown",
            "kg * m / s",
            "kg + m",
            "kg * m * m / s / s * m / m * m / m * m / m * m / m * m / m * m / m",
        ] {
            let source = SOURCE.replace(LAW, bad);
            let err = check(&source).unwrap_err();
            assert!(
                err.span.start >= source.find("coherent:").unwrap(),
                "{err:?}"
            );
        }
    }
}
