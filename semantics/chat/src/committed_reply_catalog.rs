//! The portable Fore for publishing committed conversation into one Chat Face.
use alloc::vec;
use conduit_core::{kind_id, CapabilityLimits, Kind, PortDescriptor, PortDirection, PortTemporal};

pub const COMMITTED_CHAT_FACE_KIND: &str = "chat/committed-reply-face";
pub const COMMITTED_CHAT_TURNS_FACE_KIND: &str = "chat/committed-turns-face";
pub const COMMITTED_CHAT_FACE_REVISION: &str = "conduit.chat/committed-reply-face@2";
pub const MAXIMUM_COMMITTED_CHAT_FACE_BYTES: u32 = 131_072;

pub fn committed_chat_face_contract(human_turn_kind: &str, committed_text_kind: &str) -> Kind {
    let flow = PortTemporal::Flow { closes: true };
    let port = |name: &str, kind: &str, direction, temporal| PortDescriptor {
        port_id: name.into(),
        value_kind: kind_id(kind),
        direction,
        temporal,
        abnormal_kind: None,
    };
    Kind {
        startup_parameters: vec![],
        shorthand: None,
        kind_id: kind_id(COMMITTED_CHAT_FACE_KIND),
        kind_contract_revision: COMMITTED_CHAT_FACE_REVISION.into(),
        inputs: vec![
            port("human", human_turn_kind, PortDirection::Input, flow),
            port("reply", committed_text_kind, PortDirection::Input, flow),
            port(
                "context",
                conduit_body::BODY_CONVERSATION_CONTEXT_VALUE_KIND,
                PortDirection::Input,
                PortTemporal::Current,
            ),
        ],
        outputs: vec![port(
            "face",
            conduit_face::FACE_VALUE_KIND,
            PortDirection::Output,
            flow,
        )],
        configuration: vec![],
        semantic_laws: vec![],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: crate::MAXIMUM_CHAT_HISTORY_ITEMS as u16,
            max_queue_bytes: MAXIMUM_COMMITTED_CHAT_FACE_BYTES * 2,
        },
    }
}

pub(crate) fn context_input_bound() -> conduit_core::FrontValueContract {
    conduit_core::FrontValueContract {
        location: conduit_core::FrontValueLocation::Input("context".into()),
        contract: conduit_core::CheckedValueContract::new(
            kind_id(conduit_body::BODY_CONVERSATION_CONTEXT_VALUE_KIND),
            crate::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32,
            vec![],
        )
        .expect("finite Body context"),
    }
}

pub fn committed_chat_turns_face_contract(human_turn_kind: &str, speech_event_kind: &str) -> Kind {
    let mut kind = committed_chat_face_contract(human_turn_kind, speech_event_kind);
    kind.kind_id = kind_id(COMMITTED_CHAT_TURNS_FACE_KIND);
    kind.kind_contract_revision = "conduit.chat/committed-turns-face@2".into();
    kind.semantic_laws
        .push(conduit_core::KindSemanticLaw::ValueContracts(vec![
            context_input_bound(),
        ]));
    kind
}

#[cfg(feature = "plot-catalog")]
pub fn install_committed_chat_face_catalog(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
    human_turn_kind: &str,
    committed_text_kind: &str,
) -> Result<(), alloc::string::String> {
    startup.insert(conduit_plot::KindSignature {
        kind: crate::BODY_CHAT_TURN_PROMPT_KIND.into(),
        startup_parameters: vec![conduit_plot::StartupParameterSignature {
            name: "instruction".into(),
            value_type: "Text".into(),
            default: Some(alloc::format!(
                "{:?}",
                crate::body_chat::DEFAULT_BODY_CHAT_INSTRUCTION
            )),
        }],
    })?;
    profile
        .insert_kind(crate::body_chat_turn_prompt_semantic_contract(
            human_turn_kind,
        ))
        .map_err(|why| alloc::format!("committed Chat prompt: {why}"))?;
    startup.insert(conduit_plot::KindSignature {
        kind: COMMITTED_CHAT_FACE_KIND.into(),
        startup_parameters: vec![],
    })?;
    profile
        .insert_kind(committed_chat_face_contract(
            human_turn_kind,
            committed_text_kind,
        ))
        .map_err(|why| alloc::format!("committed Chat Face: {why}"))?;
    Ok(())
}

#[cfg(feature = "plot-catalog")]
pub fn install_committed_chat_turns_face_catalog(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
    human_turn_kind: &str,
    speech_event_kind: &str,
) -> Result<(), alloc::string::String> {
    startup.insert(conduit_plot::KindSignature {
        kind: COMMITTED_CHAT_TURNS_FACE_KIND.into(),
        startup_parameters: vec![],
    })?;
    profile
        .insert_kind(committed_chat_turns_face_contract(
            human_turn_kind,
            speech_event_kind,
        ))
        .map_err(|why| alloc::format!("committed Chat turns: {why}"))?;
    install_resident_chat_face_publication(startup, profile)
}

pub const RESIDENT_CHAT_FACE_PUBLICATION_KIND: &str = "face/publish-resident-chat";

/// Publish committed Chat Face revisions to the owner of the current Play.
pub fn resident_chat_face_publication_contract() -> Kind {
    use conduit_core::{
        CheckedValueContract, FrontValueContract, FrontValueLocation, KindSemanticLaw,
        KindTerminalBehavior,
    };
    let input = conduit_core::port_id("face");
    let value_kind = kind_id(conduit_face::FACE_VALUE_KIND);
    let contract = CheckedValueContract::new(
        value_kind.clone(),
        MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
        vec![],
    )
    .expect("resident Chat Face has a finite wire extent");
    Kind {
        kind_id: kind_id(RESIDENT_CHAT_FACE_PUBLICATION_KIND),
        kind_contract_revision: "conduit.face/publish-resident-chat@2".into(),
        startup_parameters: conduit_core::data_label_startup_front(),
        shorthand: None,
        inputs: vec![PortDescriptor {
            port_id: input.clone(),
            value_kind,
            direction: PortDirection::Input,
            temporal: PortTemporal::Flow { closes: true },
            abnormal_kind: None,
        }],
        outputs: vec![],
        configuration: conduit_core::data_label_configuration(),
        semantic_laws: vec![
            KindSemanticLaw::ValueContracts(vec![FrontValueContract {
                location: FrontValueLocation::Input(input),
                contract,
            }]),
            KindSemanticLaw::Terminal(KindTerminalBehavior::CompletesWhenInputsClose),
        ],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
        },
    }
}

#[cfg(feature = "plot-catalog")]
pub fn install_resident_chat_face_publication(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    let kind = resident_chat_face_publication_contract();
    startup.insert(conduit_plot::KindSignature {
        kind: RESIDENT_CHAT_FACE_PUBLICATION_KIND.into(),
        startup_parameters: vec![conduit_plot::StartupParameterSignature {
            name: "label".into(),
            value_type: "Text".into(),
            default: None,
        }],
    })?;
    startup.insert_fore(RESIDENT_CHAT_FACE_PUBLICATION_KIND, kind.checked_front())?;
    profile
        .insert_kind(kind)
        .map_err(|why| alloc::format!("resident Chat Face publication: {why}"))
}
