//! A Chat prompt whose feedback Flow starts with one empty Text seed.
use alloc::string::ToString;
use conduit_core::{kind_id, Kind, KindIdentity};
use conduit_plot::{KindSignature, ProfileCatalog, StartupCatalog};

pub const SEEDED_BODY_CHAT_PROMPT_KIND: &str = "body/seeded-chat-prompt";

pub fn seeded_body_chat_prompt_semantic_contract() -> Kind {
    let mut kind = crate::body_chat_prompt_semantic_contract();
    kind.kind_id = kind_id(SEEDED_BODY_CHAT_PROMPT_KIND);
    kind.kind_contract_revision = KindIdentity::from("conduit.body/seeded-chat-prompt@1");
    kind
}

pub fn install_seeded_body_chat_prompt_kind(
    startup: &mut StartupCatalog,
    profile: &mut ProfileCatalog,
) -> Result<(), alloc::string::String> {
    let contract = seeded_body_chat_prompt_semantic_contract();
    startup.insert(KindSignature {
        kind: SEEDED_BODY_CHAT_PROMPT_KIND.into(),
        startup_parameters: alloc::vec![],
    })?;
    profile
        .insert_kind(contract)
        .map_err(|error| error.to_string())
}
