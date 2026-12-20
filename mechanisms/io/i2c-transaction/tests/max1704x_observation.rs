use conduit_core::{ConfigurationValue, StructuredInfoValue, StructuredInfoValueShape};
use conduit_i2c_transaction::{
    contract::{I2cContract, I2C_KIND},
    result::PreparedI2cResultEncoder,
    I2cDisposition,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram,
};

#[test]
fn max1704x_reading_preserves_fractional_charge_and_bus_outcomes() {
    let i2c = I2cContract::prepare().unwrap();
    let (startup, profile) = i2c.catalogs();
    let source = include_str!("../../../../plots/device-protocols/max1704x.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let planned = expand_canonical_plot_for_authoring(&checked, "max1704x-read", &profile).unwrap();
    assert!(planned
        .expanded
        .gears
        .iter()
        .any(|gear| gear.kind_id.as_str() == I2C_KIND));

    let decoder =
        expand_canonical_plot_for_authoring(&checked, "max1704x-read-result", &profile).unwrap();
    let ConfigurationValue::Text(program) = &decoder.expanded.gears[0].configuration[0].value
    else {
        panic!("expected checked portable decoder");
    };
    let decoder = PortableExpressionProgram::from_canonical_hex(program).unwrap();
    let mut encoder = PreparedI2cResultEncoder::new(&i2c).unwrap();
    let decode = |wire: &[u8]| {
        StructuredInfoValue::from_canonical_bytes(&decoder.evaluate(wire).unwrap()).unwrap()
    };
    let reading = decode(encoder.completed(4, &[0xce, 0x90, 0x5d, 0x12]).unwrap());
    let StructuredInfoValueShape::Variant {
        tag: "sampled",
        payload,
    } = reading.shape()
    else {
        panic!("expected one reading: {reading:?}");
    };
    let StructuredInfoValueShape::Record(fields) = payload.shape() else {
        panic!("expected one voltage and charge record");
    };
    for (name, expected) in [
        ("microvolts", 4_131_250_u64),
        ("soc_256ths_percent", 23_826),
    ] {
        let field = fields.iter().find(|field| field.name() == name).unwrap();
        assert!(
            matches!(field.value().shape(), StructuredInfoValueShape::Leaf(bytes) if bytes == expected.to_le_bytes())
        );
    }

    let invalid = decode(encoder.completed(3, &[0xce, 0x90, 0x5d]).unwrap());
    assert!(matches!(
        invalid.shape(),
        StructuredInfoValueShape::Variant {
            tag: "malformed",
            ..
        }
    ));
    let short = decode(encoder.completed(4, &[0xce, 0x90]).unwrap());
    let refused = decode(
        encoder
            .disposition(I2cDisposition::NotAcknowledged)
            .unwrap(),
    );
    for (outcome, cause) in [(short, "short"), (refused, "not-acknowledged")] {
        let StructuredInfoValueShape::Variant {
            tag: "bus",
            payload,
        } = outcome.shape()
        else {
            panic!("expected retained bus outcome");
        };
        assert!(
            matches!(payload.shape(), StructuredInfoValueShape::Variant { tag, .. } if tag == cause)
        );
    }
}
