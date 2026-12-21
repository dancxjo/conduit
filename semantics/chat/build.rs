use conduit_plot::rust_binding::{
    generate_rust_bindings_with_forms_and_external_bindings,
    semantic_core::StructuredInfoTypeShape, ExternalNativeRustBinding, RustBindingOptions,
};
use conduit_plot::{check_syntax_document, parse_syntax_document, StartupCatalog};
use std::{collections::BTreeSet, env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=types.conduit");
    let mut catalog = StartupCatalog::new();
    catalog
        .insert_value_kind_alias(
            "ResourceRef",
            conduit_plot::rust_binding::semantic_core::kind_id(
                conduit_plot::rust_binding::semantic_core::RESOURCE_REFERENCE_INFO_ID,
            ),
        )
        .expect("resource references are one exact portable leaf");
    let evidence = conduit_human::ExperienceEvidenceRequest::semantic_type()
        .expect("evidence request Type checks");
    let StructuredInfoTypeShape::Record { schema, .. } = evidence.shape() else {
        panic!("evidence request is a named record");
    };
    let evidence_identity = schema.as_str().to_owned();
    catalog
        .insert_structured_type("ExperienceEvidenceRequest", evidence.clone())
        .expect("evidence request Type installs once");
    let integration = conduit_human::ExperienceIntegrationInput::semantic_type()
        .expect("experience integration Type checks");
    let StructuredInfoTypeShape::Record { schema, .. } = integration.shape() else {
        panic!("experience integration is a named record");
    };
    let integration_identity = schema.as_str().to_owned();
    catalog
        .insert_structured_type("ExperienceIntegrationInput", integration.clone())
        .expect("experience integration Type installs once");
    let instant =
        conduit_time::NativeTemporalInstant::semantic_type().expect("reference instant Type");
    let StructuredInfoTypeShape::Record { schema, .. } = instant.shape() else {
        panic!("reference instant is a named record");
    };
    let instant_identity = schema.as_str().to_owned();
    catalog
        .insert_structured_type("TemporalInstant", instant.clone())
        .expect("reference Type installs");
    let checked = check_syntax_document(
        &parse_syntax_document(include_str!("types.conduit")),
        &catalog,
    )
    .expect("chat semantic Types must check");
    let generated = generate_rust_bindings_with_forms_and_external_bindings(
        &checked.native_types,
        &checked.type_forms,
        &[evidence, integration, instant],
        &[
            ExternalNativeRustBinding {
                semantic_identity: &instant_identity,
                rust_type_path: "conduit_time::NativeTemporalInstant",
            },
            ExternalNativeRustBinding {
                semantic_identity: &evidence_identity,
                rust_type_path: "conduit_human::ExperienceEvidenceRequest",
            },
            ExternalNativeRustBinding {
                semantic_identity: &integration_identity,
                rust_type_path: "conduit_human::ExperienceIntegrationInput",
            },
        ],
        &RustBindingOptions {
            derive_serde_for_variants: true,
            record_constructor_orders: [(
                "ConversationRequestEvidence".into(),
                vec![
                    "request-identity".into(),
                    "body-id".into(),
                    "wake-id".into(),
                    "wake-sequence".into(),
                    "context-revision".into(),
                    "model-context-sha256".into(),
                    "private-prompt-retained".into(),
                ],
            )]
            .into(),
            serde_record_types: ["ConversationRequestEvidence".into()].into(),
            public_record_fields: [
                "LiveConversationFlowProjection".into(),
                "LiveConversationStage".into(),
                "RecognitionEvidenceView".into(),
                "SpeechCommitEvidenceView".into(),
            ]
            .into(),
            serde_variant_exclusions: BTreeSet::from([
                "MessageAttachmentSlot".into(),
                "EpisodeOutcome".into(),
                "EpisodeRetentionUpdate".into(),
            ]),
            ..RustBindingOptions::default()
        },
    )
    .expect("chat semantic Types and Forms must generate exact Rust bindings");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo supplies OUT_DIR"))
        .join("semantic_types.rs");
    fs::write(&output, generated.source).expect("write generated chat bindings");

    for (name, source) in [
        (
            "episode_checkpoint_v1",
            include_str!("episode_checkpoint_v1.conduit"),
        ),
        (
            "episode_checkpoint_v2",
            include_str!("episode_checkpoint_v2.conduit"),
        ),
        (
            "episode_checkpoint_v3",
            include_str!("episode_checkpoint_v3.conduit"),
        ),
        (
            "episode_checkpoint_v4",
            include_str!("episode_checkpoint_v4.conduit"),
        ),
    ] {
        println!("cargo:rerun-if-changed={name}.conduit");
        let legacy = check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new())
            .expect("previous episode checkpoint Types must check");
        let generated = generate_rust_bindings_with_forms_and_external_bindings(
            &legacy.native_types,
            &legacy.type_forms,
            &[],
            &[],
            &RustBindingOptions::default(),
        )
        .expect("previous episode checkpoint bindings");
        fs::write(
            output.with_file_name(format!("{name}.rs")),
            generated.source,
        )
        .expect("write previous episode checkpoint bindings");
    }
}
