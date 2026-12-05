//! Exact paths and counts for the reviewed portable construction boundary.
pub const PERMITTED_CONSTRUCTORS: &[(&str, usize)] = &[
    // The two existing Core constructors retain the same total allowance
    // after the consuming builder moves into its responsibility module.
    ("architecture/core/src/capability_offer.rs", 1usize),
    ("architecture/core/src/capability_offer/builder.rs", 1),
    // This is ConduitOS's separate allocation-free machine record, not
    // conduit_core::CapabilityOffer.
    ("targets/conduitos/src/offer.rs", 2),
    ("targets/conduitos/src/text_offer.rs", 6),
    ("targets/conduitos/src/tour_timer_offer.rs", 3),
];
