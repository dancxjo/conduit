//! Authored bounded collection computations and their native numerical reference.
use crate::process::Step;

pub const STEPS: &[Step] = &[
    Step::new(
        "numerical-collections.hosted",
        "Run finite traversal, reduction, dot product, norm, normalization and cosine",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--test",
            "flow_traverse",
            "--test",
            "finite_norm",
            "--test",
            "finite_cosine",
        ],
    ),
    Step::new(
        "numerical-collections.scalar",
        "Compare prepared and portable finite F64 computation",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-plot",
            "--test",
            "ieee_f64_expression",
        ],
    ),
    Step::new(
        "numerical-collections.native-reference",
        "Compare the authored norm finalization with the selected native DSP Back",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-ai",
            "--features",
            "kernel-operation-owners,hosted-catalog-cache",
            "--test",
            "fixed_numeric_dsp_back",
        ],
    ),
];
