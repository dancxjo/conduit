use conduit_chat::{install_body_chat_catalog, BODY_CHAT_PROMPT_KIND};
use conduit_core::{kind_id, CheckedValueContract, PortTemporal, StructuredInfoType};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};

#[test]
fn spoken_and_typed_values_can_share_one_checked_conversation() {
    let source = include_str!("../../../plots/body-chat/committed-speech.conduit");
    let (startup, profile) = chat_catalog();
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

#[test]
fn spoken_mask_returns_interactions_to_the_same_chat() {
    check_mask(
        "spoken",
        include_str!("../../../plots/spoken-mask/main.conduit"),
    );
}

#[test]
fn graphical_mask_returns_interactions_to_the_same_chat() {
    check_mask(
        "native-graphical",
        include_str!("../../../plots/native-graphical-mask/main.conduit"),
    );
}

fn check_mask(name: &str, mask: &str) {
    let chat = include_str!("../../../plots/body-chat/committed-speech.conduit");
    let source = format!(
        r#"{chat}
{mask}
plot chat-mask (
    >> spoken-turn: ChatMessage...|
    show: Show >>
) {{
    chat: body-chat()
    mask: {name}()
    mask.interaction >> chat.interaction
    spoken-turn >> chat.spoken-turn
    chat.face >> mask.face
    mask.show >> show
}}"#,
    );
    let (mut startup, mut profile) = chat_catalog();
    conduit_face::install_mask_mechanism_catalog(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "chat-mask", &profile).unwrap();
    let edge = authored
        .expanded
        .connections
        .iter()
        .find(|connection| {
            connection.source_gear_id.as_str() == "chat-mask/chat/ui"
                && connection.source_port_id.as_str() == "face"
                && connection.sink_gear_id.as_str() == "chat-mask/mask/spread"
                && connection.sink_port_id.as_str() == "source"
        })
        .unwrap();
    assert_eq!(edge.value_kind, kind_id(conduit_face::FACE_VALUE_KIND));
    assert_eq!(edge.temporal, PortTemporal::Flow { closes: true });
    assert!(authored.expanded.connections.iter().any(|edge| {
        edge.source_gear_id.as_str() == "chat-mask/mask/human"
            && edge.source_port_id.as_str() == "interaction"
            && edge.sink_gear_id.as_str() == "chat-mask/chat/submit"
            && edge.sink_port_id.as_str() == "interaction"
            && edge.temporal == PortTemporal::Flow { closes: true }
    }));
    assert_eq!(authored.input_bindings.len(), 1);
    assert_eq!(
        authored.input_bindings[0].front_port_id.as_str(),
        "spoken-turn"
    );
    assert_eq!(authored.output_bindings.len(), 1);
    assert_eq!(authored.output_bindings[0].front_port_id.as_str(), "show");
}

fn chat_catalog() -> (StartupCatalog, ProfileCatalog) {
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
    (startup, profile)
}
