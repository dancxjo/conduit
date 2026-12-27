use super::*;
use conduit_body::{Body, BodyBiographyEvidence, BodyMembership};
use serde_json::{json, Value};

fn body() -> BodyLifecycleSession {
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document("plot making {\n}\n"),
        &StartupCatalog::new(),
    )
    .unwrap();
    let body = Body::born(
        checked.source_document_id,
        checked.plots[0].checked_plot_id.clone(),
        1,
        "sign/quantity-authoring".into(),
    )
    .unwrap();
    let membership = BodyMembership::new(body.body_id.clone()).unwrap();
    BodyLifecycleSession::open(
        BodyBiographyEvidence::born(body, membership, "Authoring".into()).unwrap(),
    )
    .unwrap()
}

fn project_request(body: &BodyLifecycleSession, value: Value) -> Result<Value, Refusal> {
    let draft = serde_json::from_value(value).unwrap();
    project(body, draft).map(|bytes| serde_json::from_slice(&bytes).unwrap())
}

fn accepted(result: Result<Value, Refusal>) -> Value {
    result.unwrap_or_else(|error| panic!("{}: {}", error.code, error.message))
}

fn initial(body: &BodyLifecycleSession) -> Value {
    accepted(project_request(
        body,
        json!({"body_id":body.evidence().body_id,
        "source":"plot making {\n}\n", "revision":0}),
    ))
}

fn edit(body: &BodyLifecycleSession, draft: &Value, operation: Value) -> Result<Value, Refusal> {
    project_request(
        body,
        json!({"body_id":body.evidence().body_id,
        "source":draft["source"], "revision":draft["revision"], "edit":{
            "source_document_id":draft["source_document_id"], "checked_plot_id":draft["checked_plot_id"],
            "expanded_plot_id":draft["expanded_plot_id"], "operation":operation}}),
    )
}

fn place(body: &BodyLifecycleSession, draft: &mut Value, kind: &str, label: Option<&str>) {
    *draft = accepted(edit(
        body,
        draft,
        json!({"kind":"Place", "kind_id":kind, "data_label":label}),
    ));
}

fn configure(body: &BodyLifecycleSession, draft: &mut Value, gear: &str, key: &str, value: &str) {
    let identity = draft["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|setting| {
            setting["key"] == key
                && setting["gear"]
                    .as_str()
                    .unwrap()
                    .ends_with(&format!("/{gear}"))
        })
        .unwrap()["gear"]
        .clone();
    *draft = accepted(edit(
        body,
        draft,
        json!({"kind":"Configure", "gear":identity, "key":key, "value":value}),
    ));
}

fn connect(body: &BodyLifecycleSession, draft: &mut Value, from: &str, to: &str) {
    *draft = accepted(edit(
        body,
        draft,
        json!({"kind":"Connect",
        "source":format!("port/making/{from}"), "sink":format!("port/making/{to}")}),
    ));
}

#[test]
fn quantity_draft_uses_checked_palette_names_units_and_cords_without_mutating_body() {
    let body = body();
    let before = serde_json::to_value(body.evidence()).unwrap();
    let mut draft = initial(&body);
    let display = draft["palette"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "face/quantity")
        .unwrap();
    assert_eq!(display["requires_data_label"], true);
    assert!(display["tags"]
        .as_array()
        .unwrap()
        .contains(&json!("gauge")));
    for (unit, label, scalar) in [
        ("°C", "Simulated temperature", "200000"),
        ("%", "Simulated humidity", "650000"),
    ] {
        draft = initial(&body);
        place(&body, &mut draft, "scalar/literal", None);
        place(&body, &mut draft, "math/map-quantity", None);
        place(&body, &mut draft, "structured-info/wrap-quantity", None);
        place(&body, &mut draft, "face/quantity", Some(label));
        configure(&body, &mut draft, "literal", "value", scalar);
        configure(&body, &mut draft, "map-quantity", "unit", unit);
        connect(
            &body,
            &mut draft,
            "literal/output/value",
            "map-quantity/input/in",
        );
        connect(
            &body,
            &mut draft,
            "map-quantity/output/out",
            "wrap-quantity/input/in",
        );
        connect(
            &body,
            &mut draft,
            "wrap-quantity/output/out",
            "quantity/input/input",
        );
        let source = draft["source"].as_str().unwrap();
        assert!(source.contains(&format!("face/quantity(\"{label}\")")));
        assert!(source.contains(unit));
        let reopened = accepted(project_request(
            &body,
            json!({"body_id":body.evidence().body_id,
            "source":source, "revision":draft["revision"]}),
        ));
        assert_eq!(reopened["checked_plot_id"], draft["checked_plot_id"]);
        assert_eq!(reopened["source_document_id"], draft["source_document_id"]);
        assert_eq!(reopened["relationships"], draft["relationships"]);
    }
    let previous = draft["checked_plot_id"].clone();
    configure(&body, &mut draft, "literal", "value", "500000");
    assert_ne!(draft["checked_plot_id"], previous);
    assert_eq!(serde_json::to_value(body.evidence()).unwrap(), before);
}

#[test]
fn measurement_history_keeps_the_required_typed_profile_and_real_series_path() {
    let body = body();
    let mut draft = initial(&body);
    for kind in [
        "math/map-quantity",
        "data/measurement-observation",
        "data/measurement-count-window",
        "data/measurement-plot",
    ] {
        place(&body, &mut draft, kind, None);
    }
    place(
        &body,
        &mut draft,
        "face/measurement-plot",
        Some("Simulated humidity history"),
    );
    configure(&body, &mut draft, "map-quantity", "unit", "%");
    configure(
        &body,
        &mut draft,
        "measurement-observation",
        "clock-basis",
        "simulation-occurrence",
    );
    connect(
        &body,
        &mut draft,
        "map-quantity/output/out",
        "measurement-observation/input/quantity",
    );
    let temporal = edit(
        &body,
        &draft,
        json!({"kind":"Connect",
        "source":"port/making/measurement-observation/output/measurement",
        "sink":"port/making/measurement-count-window/input/measurement"}),
    )
    .err()
    .unwrap();
    assert_eq!(temporal.code, "IncompatiblePorts");
    assert!(temporal.message.contains("IncompatibleTemporal"));
    connect(
        &body,
        &mut draft,
        "measurement-count-window/output/window",
        "measurement-plot/input/window",
    );
    connect(
        &body,
        &mut draft,
        "measurement-plot/output/series",
        "measurement-plot-2/input/series",
    );
    let error = edit(
        &body,
        &draft,
        json!({"kind":"Connect",
        "source":"port/making/map-quantity/output/out",
        "sink":"port/making/measurement-count-window/input/profile"}),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "IncompatiblePorts");
    // Authoring leaves this explicit policy input open. It cannot manufacture
    // retention policy, a closed measurement flow, execution authority or a running Play.
    assert!(!draft["source"]
        .as_str()
        .unwrap()
        .contains(">> measurement-count-window.profile"));
    assert!(draft["source"]
        .as_str()
        .unwrap()
        .contains("measurement-plot.series >> measurement-plot-2.series"));
}

#[test]
fn names_settings_and_incompatible_cords_refuse_before_replacing_checked_source() {
    let body = body();
    let mut draft = initial(&body);
    for label in [Value::Null, json!(""), json!(" \n ")] {
        assert!(edit(
            &body,
            &draft,
            json!({"kind":"Place", "kind_id":"face/quantity", "data_label":label})
        )
        .is_err());
    }
    place(&body, &mut draft, "scalar/literal", None);
    place(&body, &mut draft, "math/map-quantity", None);
    place(
        &body,
        &mut draft,
        "face/quantity",
        Some("Simulated \"room\" \\ humidity"),
    );
    let identity = draft["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|setting| setting["key"] == "unit")
        .unwrap()["gear"]
        .clone();
    for (key, value) in [
        ("unit", "not-a-unit"),
        ("quantization", "invent"),
        ("target-minimum", "0; output: file/copy"),
    ] {
        let error = edit(
            &body,
            &draft,
            json!({"kind":"Configure", "gear":identity, "key":key, "value":value}),
        )
        .err()
        .unwrap();
        assert_eq!(error.code, "InvalidSetting");
    }
    let error = edit(
        &body,
        &draft,
        json!({"kind":"Connect", "source":"port/making/literal/output/value",
        "sink":"port/making/quantity/input/input"}),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "IncompatiblePorts");
    let mut stale = json!({"body_id":body.evidence().body_id,"source":draft["source"],"revision":draft["revision"],
        "edit":{"source_document_id":"stale","checked_plot_id":draft["checked_plot_id"],"expanded_plot_id":draft["expanded_plot_id"],
        "operation":{"kind":"Place","kind_id":"scalar/literal"}}});
    assert_eq!(
        project_request(&body, stale.clone()).err().unwrap().code,
        "StaleDraft"
    );
    stale["body_id"] = json!("other-body");
    assert_eq!(
        project_request(&body, stale).err().unwrap().code,
        "StaleBody"
    );
}
