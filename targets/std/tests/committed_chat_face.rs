use conduit_chat::{install_body_chat_catalog, BODY_CHAT_PROMPT_KIND};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};

#[test]
fn spoken_and_typed_values_can_share_one_checked_conversation() {
    use conduit_core::{kind_id, CheckedValueContract, StructuredInfoType};
    let source = include_str!("../../../plots/body-chat/committed-speech.conduit");
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile).unwrap();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    conduit_ai::install_model_text_catalog(&mut startup, &mut profile).unwrap();
    install_body_chat_catalog(&mut startup, &mut profile).unwrap();

    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    let text = kind_id(conduit_text::TEXT_VALUE_KIND);
    let schema = StructuredInfoType::leaf(text.clone()).unwrap();
    let envelope =
        CheckedValueContract::new(text, conduit_chat::MAXIMUM_CHAT_MESSAGE_BYTES, vec![]).unwrap();
    conduit_semantic_catalog::install_flow_merge_finite_kind(
        &envelope,
        &schema,
        &mut startup,
        &mut profile,
    )
    .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "body-chat", &profile).unwrap();

    let inputs = authored
        .input_bindings
        .iter()
        .map(|input| input.front_port_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(inputs.len(), 2);
    assert!(inputs.contains(&"interaction") && inputs.contains(&"spoken-turn"));
    assert_eq!(authored.output_bindings.len(), 1);
    assert_eq!(authored.output_bindings[0].front_port_id.as_str(), "face");
    let count = |kind| {
        authored
            .expanded
            .gears
            .iter()
            .filter(|gear| gear.kind_id.as_str() == kind)
            .count()
    };
    assert_eq!(count(BODY_CHAT_PROMPT_KIND), 1);
    assert_eq!(count("chat/state"), 1);
    assert_eq!(count("llm/generate-flow"), 1);
    assert_eq!(count("flow/merge/finite"), 1);
    assert_eq!(count(conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND), 1);
    let provisional = source
        .replace(">> spoken-turn: ChatMessage...|", ">> audio: PcmFrames...|")
        .replace("    spoken-text: ", r#"    recognize: speech/recognize-stream(language-request = { language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty) })
    spoken-text: "#)
        .replace("    spoken-turn >> spoken-text.message", "    audio >> recognize.audio\n    recognize.events >> spoken-text.message");
    let attempted = check_syntax_document(&parse_syntax_document(&provisional), &startup)
        .map_err(|failure| format!("{failure:?}"))
        .and_then(|checked| {
            expand_canonical_plot_for_authoring(&checked, "body-chat", &profile)
                .map_err(|failure| format!("{failure:?}"))
        });
    match attempted {
        Ok(_) => panic!("provisional recognition entered committed Chat"),
        Err(refusal) => {
            assert!(refusal.contains("CND-FRM-045"), "{refusal}");
            assert!(refusal.contains("speech/recognition-event@1"), "{refusal}");
            assert!(refusal.contains("chat/message@1"), "{refusal}");
        }
    }
}
