//! Only a bare finite scalar can omit the general structured contract path.
use conduit_plot::rust_binding::{generate_rust_bindings, RustBindingOptions};
#[path = "common/generated_rust.rs"]
mod generated_rust;

#[test]
fn generated_finite_float_constructors_preserve_refinements() {
    let syntax = conduit_plot::parse_syntax_document(
        "type Small = F32 finite\ntype Wide = F64 finite\ntype Probability = F32 finite in 0.0..=1.0\n",
    );
    let checked =
        conduit_plot::check_syntax_document(&syntax, &conduit_plot::StartupCatalog::new()).unwrap();
    let generated =
        generate_rust_bindings(&checked.native_types, &RustBindingOptions::default()).unwrap();
    assert_eq!(generated.source.matches("if !value.is_finite()").count(), 2);
    generated_rust::exercise(&generated.source, EXERCISE, 1, "finite-float");
}

const EXERCISE: &str = r#"
#[cfg(test)]
mod acceptance {
    use super::*;
    #[test]
    fn finite_and_ranged() {
        for number in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
            assert!(matches!(Wide::new(number.into()), Err(NativeBindingRefusal::ViolatedConstraint {
                representation_path, refusal: conduit_core::ValueConstraintRefusal::FloatFinite,
            }) if representation_path.is_empty()));
            assert!(Small::new((number as f32).into()).is_err());
        }
        for number in [-0.0f64, f64::MAX, f64::from_bits(1)] {
            let value = Wide::new(number.into()).unwrap();
            let decoded = Wide::from_structured(value.into_structured().unwrap()).unwrap();
            assert_eq!(decoded.get().value().to_bits(), number.to_bits());
        }
        assert!(Probability::new(1.0f32.into()).is_ok());
        assert!(Probability::new(1.5f32.into()).is_err());
        assert!(Probability::new(f32::NAN.into()).is_err());
    }
}
"#;
