use conduit_body::{
    Body, BodyConversationContext, BodyConversationContextBasis, BodyConversationHost,
    BodyConversationLine,
};
use conduit_chat::{
    BODY_CHAT_PROMPT_KIND, BodyChatPromptState, BodyChatRole, MAXIMUM_BODY_CHAT_HISTORY_ITEMS,
    MAXIMUM_BODY_CHAT_PROMPT_BYTES, install_body_chat_catalog,
};
use conduit_core::{
    ActivePlayId, CheckedPlotId, HostId, LineAvailability, PlanId, SignId, SourceDocumentId,
};
use conduit_plot::{
    ProfileCatalog, StartupCatalog, check_syntax_document, expand_canonical_plot_for_authoring,
    parse_syntax_document,
};

fn context() -> BodyConversationContext {
    let body = Body::born(
        SourceDocumentId::from("source/roseau"),
        CheckedPlotId::from("checked/roseau"),
        1,
        SignId::from("sign/born"),
    )
    .unwrap();
    let (body, wake) = body.wake(4, SignId::from("sign/wake")).unwrap();
    BodyConversationContext {
        schema: "conduit.body/conversation-context-value@2".into(),
        display_name: "Roseau".into(),
        body_id: body.body_id.clone(),
        wake_id: wake.wake_id.clone(),
        wake_sequence: 4,
        basis: BodyConversationContextBasis {
            body_id: body.body_id.clone(),
            wake_id: wake.wake_id.clone(),
            wake_sequence: 4,
            revision: 0,
        },
        hosts: vec![BodyConversationHost {
            host_id: HostId::from("Latimer"),
            present: true,
        }],
        active_plots: vec!["Tour".into()],
        current_plan_id: None,
        active_play_id: None,
        lines: vec![],
        recent_sign_ids: vec![],
    }
}

#[test]
fn prompt_uses_bounded_owned_history_and_current_body_truth() {
    let encoded = serde_json::to_vec(&context()).unwrap();
    let mut state = BodyChatPromptState::new(&encoded, 4).unwrap();
    let first = state.request(b"What are you doing?").unwrap();
    let prompt = String::from_utf8(first.encoded_request).unwrap();
    assert!(prompt.contains("Roseau"));
    let object: serde_json::Value = serde_json::from_str(&prompt).unwrap();
    assert_eq!(object["schema"], "conduit.body/chat-prompt-value@4");
    assert!(object.get("current_activity").is_none());
    let positions = ["body", "history", "current_message", "instruction"]
        .map(|field| prompt.find(&format!("\"{field}\":")).unwrap());
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(prompt.contains("\"present_hosts\":1"));
    assert!(prompt.contains("\"active_plots\":1"));
    assert!(!prompt.contains("Latimer"));
    assert!(!prompt.contains("Tour"));
    for forbidden in [
        "body_id",
        "wake_id",
        "current_plan_id",
        "active_play_id",
        "line_id",
        "sign_id",
    ] {
        assert!(!prompt.contains(forbidden), "prompt leaked {forbidden}");
    }
    assert!(!prompt.to_ascii_lowercase().contains("ollama"));
    state.record_response(b"I am running the Tour.").unwrap();
    for index in 0..MAXIMUM_BODY_CHAT_HISTORY_ITEMS + 2 {
        state
            .request(format!("message {index}").as_bytes())
            .unwrap();
    }
    assert_eq!(state.history().len(), 4);
    assert!(matches!(
        state.history().back().unwrap().role(),
        BodyChatRole::Human
    ));
}

#[test]
fn model_summary_is_stable_across_internal_ids_and_changes_with_human_truth() {
    let exact = context();
    let baseline = conduit_chat::BodyConversationalSummary::project(&exact)
        .unwrap()
        .canonical_bytes()
        .unwrap();
    let other_body = Body::born(
        SourceDocumentId::from("unrelated/source/identity"),
        CheckedPlotId::from("unrelated/checked/identity"),
        1,
        SignId::from("unrelated/sign/born"),
    )
    .unwrap();
    let (_, other_wake) = other_body
        .wake(99, SignId::from("unrelated/sign/wake"))
        .unwrap();
    let mut ids_changed = exact.clone();
    ids_changed.body_id = other_wake.body_id.clone();
    ids_changed.wake_id = other_wake.wake_id.clone();
    ids_changed.wake_sequence = 99;
    ids_changed.basis = BodyConversationContextBasis {
        body_id: other_wake.body_id,
        wake_id: other_wake.wake_id,
        wake_sequence: 99,
        revision: 72,
    };
    ids_changed.hosts[0].host_id = HostId::from("opaque/other-host-id");
    ids_changed.active_plots[0] = "opaque/other-source-document-id".into();
    let changed_ids = conduit_chat::BodyConversationalSummary::project(&ids_changed)
        .unwrap()
        .canonical_bytes()
        .unwrap();
    assert_eq!(baseline, changed_ids);

    ids_changed.hosts[0].present = false;
    ids_changed.active_plots.push("another-plot".into());
    ids_changed.current_plan_id = Some(PlanId::from("opaque/plan"));
    ids_changed.active_play_id = Some(ActivePlayId::from("opaque/play"));
    let relevant = conduit_chat::BodyConversationalSummary::project(&ids_changed).unwrap();
    assert_eq!(*relevant.present_hosts(), 0);
    assert_eq!(*relevant.offline_hosts(), 1);
    assert_eq!(*relevant.active_plots(), 2);
    assert_eq!(relevant.execution(), "playing");
    assert_ne!(baseline, relevant.canonical_bytes().unwrap());
}

#[test]
fn model_summary_counts_degraded_lines_without_exposing_line_or_host_ids() {
    let mut exact = context();
    exact.lines = vec![
        BodyConversationLine {
            line_id: "private/ready-line".into(),
            source_host_id: HostId::from("private/source-a"),
            target_host_id: HostId::from("private/target-a"),
            availability: Some(LineAvailability::Ready),
            availability_sign_id: Some(SignId::from("private/sign/ready")),
        },
        BodyConversationLine {
            line_id: "private/degraded-line".into(),
            source_host_id: HostId::from("private/source-b"),
            target_host_id: HostId::from("private/target-b"),
            availability: Some(LineAvailability::Unavailable),
            availability_sign_id: Some(SignId::from("private/sign/degraded")),
        },
        BodyConversationLine {
            line_id: "private/unknown-line".into(),
            source_host_id: HostId::from("private/source-c"),
            target_host_id: HostId::from("private/target-c"),
            availability: None,
            availability_sign_id: None,
        },
    ];
    let summary = conduit_chat::BodyConversationalSummary::project(&exact).unwrap();
    let encoded = summary.canonical_bytes().unwrap();
    assert_eq!(
        (
            *summary.ready_lines(),
            *summary.unavailable_lines(),
            *summary.unknown_lines()
        ),
        (1, 1, 1)
    );
    assert!(encoded.len() <= conduit_chat::MAXIMUM_BODY_CONVERSATIONAL_SUMMARY_BYTES);
    let encoded = String::from_utf8(encoded).unwrap();
    assert!(!encoded.contains("private/"));
}

#[test]
fn each_request_binds_the_context_basis_it_consumed_without_erasing_history() {
    let initial = context();
    let encoded = conduit_chat::encode_body_conversation_context(&initial).unwrap();
    let mut state = BodyChatPromptState::new(&encoded, 4).unwrap();
    state.record_response(b"Earlier response").unwrap();
    let first = state.request(b"first").unwrap();
    let mut replacement = initial;
    replacement.basis.revision = 1;
    replacement.hosts[0].present = false;
    let replacement = conduit_chat::encode_body_conversation_context(&replacement).unwrap();
    state.replace_context(&replacement).unwrap();
    let second = state.request(b"second").unwrap();
    assert_eq!(first.context_basis.revision, 0);
    assert_eq!(second.context_basis.revision, 1);
    assert_ne!(first.model_context_sha256, second.model_context_sha256);
    assert_ne!(first.request_identity, second.request_identity);
    assert!(
        state
            .history()
            .iter()
            .any(|item| item.text().get() == "Earlier response")
    );
}

#[test]
fn prompt_keeps_owned_history_but_sends_only_the_recent_suffix_that_fits() {
    let encoded = serde_json::to_vec(&context()).unwrap();
    let mut state = BodyChatPromptState::new(&encoded, MAXIMUM_BODY_CHAT_HISTORY_ITEMS).unwrap();
    for index in 0..MAXIMUM_BODY_CHAT_HISTORY_ITEMS {
        let message = format!("human-{index:02}-{}", "h".repeat(180));
        state.request(message.as_bytes()).unwrap();
        let response = format!("body-{index:02}-{}", "b".repeat(180));
        state.record_response(response.as_bytes()).unwrap();
    }
    let request = state.request(b"what is current?").unwrap();
    let prompt = String::from_utf8(request.encoded_request).unwrap();
    assert!(prompt.len() <= MAXIMUM_BODY_CHAT_PROMPT_BYTES);
    assert!(!prompt.contains("human-00-"));
    assert!(prompt.contains("body-15-"));
    assert_eq!(state.history().len(), MAXIMUM_BODY_CHAT_HISTORY_ITEMS);
}

#[test]
fn prompt_keeps_escaped_and_multibyte_message_values() {
    let encoded = serde_json::to_vec(&context()).unwrap();
    let mut state = BodyChatPromptState::new(&encoded, 4).unwrap();
    let message = "I said \"hello\".\nThe next word is café.";
    let request = state.request(message.as_bytes()).unwrap();
    let prompt: serde_json::Value = serde_json::from_slice(&request.encoded_request).unwrap();
    assert_eq!(prompt["current_message"], message);
}

#[test]
fn canonical_body_chat_is_an_ordinary_checked_plot() {
    let source = include_str!("../../../plots/body-chat/main.conduit");
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile).unwrap();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    conduit_ai::install_model_text_catalog(&mut startup, &mut profile).unwrap();
    install_body_chat_catalog(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let resident =
        expand_canonical_plot_for_authoring(&checked, "resident-body-chat", &profile).unwrap();
    let [resident_input] = resident.input_bindings.as_slice() else {
        panic!("resident chat must offer exactly one interaction input");
    };
    let [resident_output] = resident.output_bindings.as_slice() else {
        panic!("resident chat must expose exactly one Face");
    };
    assert_eq!(resident_input.front_port_id.as_str(), "chat-interaction");
    assert_eq!(resident_output.front_port_id.as_str(), "chat-face");
    let authored = expand_canonical_plot_for_authoring(&checked, "body-chat", &profile).unwrap();
    assert_eq!(authored.input_bindings.len(), 1);
    assert_eq!(
        authored.input_bindings[0].front_port_id.as_str(),
        "interaction"
    );
    assert_eq!(authored.output_bindings.len(), 1);
    assert_eq!(authored.output_bindings[0].front_port_id.as_str(), "face");
    assert!(
        authored
            .expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == BODY_CHAT_PROMPT_KIND)
    );
    assert!(
        authored
            .expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == conduit_chat::BODY_CONVERSATION_CONTEXT_KIND)
    );
    for forbidden in [
        "ollama",
        "http",
        "websocket",
        "microphone",
        "speaker",
        "dom",
    ] {
        assert!(!source.to_ascii_lowercase().contains(forbidden));
    }
}

#[test]
fn identical_wording_in_distinct_admitted_turns_yields_distinct_model_requests() {
    let encoded = conduit_chat::encode_body_conversation_context(&context()).unwrap();
    let mut first = BodyChatPromptState::new(&encoded, 4).unwrap();
    let mut second = first.clone();
    assert!(first.request_for_turn(b"What time is it?", "").is_err());
    assert!(first.history().is_empty());

    let first = first
        .request_for_turn(b"What time is it?", "tongues/first/turn")
        .unwrap();
    let second = second
        .request_for_turn(b"What time is it?", "tongues/second/turn")
        .unwrap();
    assert_ne!(first.request_identity, second.request_identity);
    assert_eq!(first.model_context_sha256, second.model_context_sha256);
    for (request, identity) in [
        (first, "tongues/first/turn"),
        (second, "tongues/second/turn"),
    ] {
        let prompt: serde_json::Value = serde_json::from_slice(&request.encoded_request).unwrap();
        assert_eq!(prompt["schema"], "conduit.body/chat-prompt-value@5");
        assert_eq!(prompt["current_activity"], "answering_current_message");
        let raw = std::str::from_utf8(&request.encoded_request).unwrap();
        let positions = [
            "history",
            "instruction",
            "current_activity",
            "current_message",
        ]
        .map(|field| raw.find(&format!("\"{field}\":")).unwrap());
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(prompt["source_turn_identity"], identity);
        assert_eq!(prompt["request_identity"], request.request_identity);
    }
}

#[test]
fn both_prompt_contracts_admit_the_entire_context_cord() {
    let context = conduit_chat::body_conversation_context_semantic_contract();
    for prompt in [
        conduit_chat::body_chat_prompt_semantic_contract(),
        conduit_chat::body_chat_turn_prompt_semantic_contract("test/turn"),
    ] {
        assert!(prompt.limits.max_queue_bytes >= context.limits.max_queue_bytes);
        assert!(prompt.limits.max_queue_bytes >= MAXIMUM_BODY_CHAT_PROMPT_BYTES as u32);
    }
}

#[test]
fn current_exchange_does_not_reuse_the_previous_topic_as_activity() {
    let encoded = conduit_chat::encode_body_conversation_context(&context()).unwrap();
    let mut state = BodyChatPromptState::new(&encoded, 4).unwrap();
    state.request_for_turn(b"Explain tides.", "turn/1").unwrap();
    state.record_response(b"The Moon attracts water.").unwrap();
    let request = state
        .request_for_turn(b"What are you doing?", "turn/2")
        .unwrap();
    let prompt: serde_json::Value = serde_json::from_slice(&request.encoded_request).unwrap();
    assert_eq!(prompt["current_activity"], "answering_current_message");
    assert_eq!(prompt["source_turn_identity"], "turn/2");
    assert_eq!(prompt["current_message"], "What are you doing?");
    assert_eq!(prompt["history"].as_array().unwrap().len(), 2);
    assert!(prompt["history"].to_string().contains("tides"));
    assert!(request.encoded_request.len() <= conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES);
}
