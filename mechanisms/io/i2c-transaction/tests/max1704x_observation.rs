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

    let decoder = program("max1704x-read-result", &i2c);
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

fn program(entry: &str, i2c: &I2cContract) -> PortableExpressionProgram {
    let (startup, profile) = i2c.catalogs();
    let source = include_str!("../../../../plots/device-protocols/max1704x.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let expanded = expand_canonical_plot_for_authoring(&checked, entry, &profile).unwrap();
    let ConfigurationValue::Text(program) = &expanded.expanded.gears[0].configuration[0].value
    else {
        panic!("expected checked portable expression");
    };
    PortableExpressionProgram::from_canonical_hex(program).unwrap()
}

#[test]
fn max1704x_request_is_one_read_without_configuration_writes() {
    let i2c = I2cContract::prepare().unwrap();
    let request = program("max1704x-read-request", &i2c)
        .evaluate(&[])
        .unwrap();
    let decoded = conduit_i2c_transaction::decode::PreparedI2cDecoder::new(&i2c)
        .unwrap()
        .decode(&request)
        .unwrap();
    let request = decoded.transaction().unwrap();
    assert_eq!(request.address(), 0x36);
    assert_eq!(request.write(), &[0x02]);
    assert_eq!(request.read_length(), 4);
}

#[cfg(all(target_os = "linux", feature = "linux-i2c-dev"))]
#[test]
#[ignore = "requires an exclusively assigned Linux I2C bus with a single-cell MAX1704x gauge"]
fn linux_max1704x_reads_assigned_hardware() {
    use conduit_i2c_transaction::{linux::LinuxI2cProvider, I2cProvider};
    let device = std::env::var_os("CONDUIT_PROOF_I2C_DEVICE").expect("assign the proof bus");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(device)
        .unwrap();
    let i2c = I2cContract::prepare().unwrap();
    let request = program("max1704x-read-request", &i2c)
        .evaluate(&[])
        .unwrap();
    let decoded = conduit_i2c_transaction::decode::PreparedI2cDecoder::new(&i2c)
        .unwrap()
        .decode(&request)
        .unwrap();
    let request = decoded.transaction().unwrap();
    assert_eq!(
        (request.address(), request.write(), request.read_length()),
        (0x36, &[0x02][..], 4)
    );

    // The proof operator assigns this controller exclusively for this bounded
    // one-shot read, using a kernel controller with synchronous transfers.
    let mut provider = unsafe { LinuxI2cProvider::from_owned_attachment(file) }.unwrap();
    let mut sample = [0; 4];
    assert_eq!(provider.transact(&request, &mut sample), Ok(4));
    provider.revoke();
    let mut encoded = PreparedI2cResultEncoder::new(&i2c).unwrap();
    let decoder = program("max1704x-read-result", &i2c);
    let result = decoder
        .evaluate(encoded.completed(4, &sample).unwrap())
        .unwrap();
    let observation = StructuredInfoValue::from_canonical_bytes(&result).unwrap();
    let StructuredInfoValueShape::Variant {
        tag: "sampled",
        payload,
    } = observation.shape()
    else {
        panic!("expected physical battery telemetry");
    };
    let StructuredInfoValueShape::Record(fields) = payload.shape() else {
        panic!("expected named telemetry quantities");
    };
    let quantity = |name| {
        let field = fields.iter().find(|field| field.name() == name).unwrap();
        let StructuredInfoValueShape::Leaf(bytes) = field.value().shape() else {
            panic!("expected scalar");
        };
        u64::from_le_bytes(bytes.try_into().unwrap())
    };
    let voltage = quantity("microvolts");
    let soc = quantity("soc_256ths_percent");
    assert!((2_000_000..=5_000_000).contains(&voltage));
    assert!(soc <= 110 * 256);
    println!("VCELL={voltage} uV, SOC={soc}/256 percent, wire={sample:02x?}");
}
