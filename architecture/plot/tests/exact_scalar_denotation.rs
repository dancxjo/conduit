//! The same ordered arithmetic has distinct meaning at each checked Fore.
use conduit_core::{
    ConfigurationValue, ExactNumericWork, ExactRational, MathematicalValue, MathematicalValueView,
    PreparedMathematicalValueBuilder, Scalar, MATHEMATICAL_VALUE_MAX_ENCODED_BYTES,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram, PreparedPortableExpressionEvaluator, ProfileCatalog, StartupCatalog,
};
#[path = "common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;

fn program(
    input: &str,
    output: &str,
    expression: &str,
) -> Result<PortableExpressionProgram, String> {
    let source =
        format!("plot exact (\n >> value: {input}\n result: {output} >>\n) = ({expression})\n");
    let syntax = parse_syntax_document(&source);
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked =
        check_syntax_document(&syntax, &StartupCatalog::new()).map_err(|e| format!("{e:?}"))?;
    let expanded = expand_canonical_plot_for_authoring(&checked, "exact", &ProfileCatalog::new())
        .map_err(|e| format!("{e:?}"))?;
    let ConfigurationValue::Text(encoded) = &expanded.expanded.gears[0].configuration[0].value
    else {
        panic!("expression")
    };
    Ok(PortableExpressionProgram::from_canonical_hex(encoded).unwrap())
}

fn rational(n: i128, d: i128) -> Vec<u8> {
    let mut work = ExactNumericWork::new(100_000_000);
    let mut bytes = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let len = MathematicalValue::rational(ExactRational::ratio(n, d, &mut work).unwrap())
        .encode(&mut bytes)
        .unwrap();
    bytes.truncate(len);
    bytes
}

fn parity(ty: &str, expression: &str, input: &[u8], expected: &[u8]) {
    let program = program(ty, ty, expression).unwrap();
    assert_eq!(program.evaluate(input).unwrap(), expected);
    let mut prepared = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let (_, cost) = allocation_probe::observe(|| {
        for _ in 0..16 {
            assert_eq!(prepared.evaluate(input).unwrap(), expected);
        }
    });
    assert_eq!((cost.allocations, cost.reallocations), (0, 0));
}

#[test]
fn division_obeys_each_checked_type_before_the_multiply() {
    let expr = "(. / 3) * 3";
    parity("MathematicalValue", expr, &rational(1, 1), &rational(1, 1));
    parity(
        "Scalar",
        expr,
        &Scalar::from_raw_microunits(1_000_000).encode(),
        &Scalar::from_raw_microunits(999_999).encode(),
    );
    parity("I64", expr, &1i64.to_le_bytes(), &0i64.to_le_bytes());
    for input in ["Scalar", "I64", "F32", "F64"] {
        assert!(
            program(input, "MathematicalValue", expr).is_err(),
            "{input}"
        );
    }
}

#[test]
fn decimal_and_fractional_sources_import_as_one_exact_node() {
    let mut builder =
        PreparedMathematicalValueBuilder::new(131072, MATHEMATICAL_VALUE_MAX_ENCODED_BYTES)
            .unwrap();
    let mut work = ExactNumericWork::new(100_000_000);
    let mut output = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let expected = rational(3, 10);
    let mut previous = None;
    for expr in [". + 0.2", ". + (1 / 5)", ". + 0.200000000000000000"] {
        let program = program("MathematicalValue", "MathematicalValue", expr).unwrap();
        let mut prepared = PreparedPortableExpressionEvaluator::new(&program).unwrap();
        let input = rational(1, 10);
        let (root, cost) = allocation_probe::observe(|| {
            let bytes = prepared.evaluate(&input).unwrap();
            let view = MathematicalValueView::decode(bytes, &mut work).unwrap();
            let root = builder.append_value(&view, &mut work).unwrap();
            let n = builder.encode(root, &mut output, &mut work).unwrap();
            assert_eq!(&output[..n], expected.as_slice());
            root
        });
        assert_eq!((cost.allocations, cost.reallocations), (0, 0));
        assert_eq!(*previous.get_or_insert(root), root);
    }
}
