use conduit_plot::{check_syntax_document, format_syntax, parse_syntax_document, StartupCatalog};

#[test]
fn new_containers_reuse_legacy_checked_types_and_preserve_source_identity() {
    let source = "type Sample = F32 finite\n\
        type Vector<T, N: U16> = collection<T, N>\n\
        type Buffer<T, N: U16> = sequence<T, N>\n\
        type Window = {\n samples: Vector<Sample, (2 + 1) * 64>\n history: collection<Vector<Sample, 64>, 2>\n readings: Buffer<Sample, 3>\n label: Text <= 64B\n}\n";
    let legacy = source
        .replace("collection<T, N>", "collection T = N")
        .replace("sequence<T, N>", "sequence T <= N")
        .replace(
            "collection<Vector<Sample, 64>, 2>",
            "collection Vector<Sample, 64> = 2",
        );
    let catalog = StartupCatalog::new();
    let syntax = parse_syntax_document(source);
    assert_eq!(syntax.round_trip(), source);
    assert_ne!(
        syntax.source_document_id(),
        parse_syntax_document(&legacy).source_document_id()
    );
    let checked = check_syntax_document(&syntax, &catalog).unwrap();
    let formatted = format_syntax(source, &catalog).unwrap();
    assert!(formatted.contains("collection<Vector<Sample, 64>, 2>"));
    assert_eq!(format_syntax(&formatted, &catalog).unwrap(), formatted);
    let formatted = check_syntax_document(&parse_syntax_document(&formatted), &catalog).unwrap();
    assert_eq!(checked.native_types, formatted.native_types);
    let legacy = check_syntax_document(&parse_syntax_document(&legacy), &catalog).unwrap();
    assert_eq!(checked.native_types, legacy.native_types);
}

#[test]
fn invalid_constructor_arguments_refuse_at_the_existing_type_boundary() {
    let catalog = StartupCatalog::new();
    for (application, diagnostic) in [
        ("collection<U8>", "expects exactly two arguments"),
        ("sequence<U8, 3, 4>", "expects exactly two arguments"),
        ("collection<U8, 65535 + 1>", "overflows U16"),
        ("sequence<U8, 0>", "finite profile"),
    ] {
        let source = format!("type Invalid = {application}\n");
        let syntax = parse_syntax_document(&source);
        let error = check_syntax_document(&syntax, &catalog).unwrap_err();
        assert!(
            error.message.contains(diagnostic),
            "{application}: {error:?}"
        );
        assert!(error.span.start < error.span.end);
    }
}
