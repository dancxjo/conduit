use crate::checked_syntax::{CheckedPoolDeclaration, SyntaxCheckDiagnostic, SyntaxCheckError};
use crate::prelude::*;
use crate::syntax::{BackStatement, PlotSyntax};
use alloc::collections::{BTreeMap, BTreeSet};
use conduit_core::CheckedFront;

pub(super) fn check_pool_declarations(
    plot: &PlotSyntax,
    front_names: &BTreeSet<String>,
    plot_fronts: &BTreeMap<String, CheckedFront>,
    catalog: &crate::StartupCatalog,
) -> Result<(BTreeSet<String>, Vec<CheckedPoolDeclaration>), SyntaxCheckDiagnostic> {
    let mut declarations = Vec::new();
    let mut pool_names = BTreeSet::new();
    for statement in &plot.back {
        let BackStatement::Pool(pool) = statement else {
            continue;
        };
        if front_names.contains(&pool.name.text) || !pool_names.insert(pool.name.text.clone()) {
            return Err(
                SyntaxCheckError::DuplicateGear(pool.name.text.clone()).diagnostic(pool.span)
            );
        }
        // Resolve the same scoped Fore used by an ordinary invocation. A
        // startup signature alone supplies no runtime ports or flow contract.
        let name = &pool.member_plot.text;
        let member_front = plot_fronts
            .get(name)
            .or_else(|| catalog.fore(name))
            .ok_or_else(|| {
                SyntaxCheckDiagnostic {
                    code: "CND-FRM-028",
                    span: pool.member_plot.span,
                    message: format!("pool member '{name}' needs a declared Plot or a catalog Kind with a complete checked Fore"),
                }
            })?;
        declarations.push(CheckedPoolDeclaration {
            name: pool.name.text.clone(),
            member_plot: name.clone(),
            member_front: member_front.clone(),
            maximum_members: pool.maximum_members,
        });
    }
    declarations.sort_by(|left, right| left.name.cmp(&right.name));
    Ok((pool_names, declarations))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        check_syntax_document, expand_canonical_plot, parse_syntax_document, KindProjection,
        KindSignature, ProfileCatalog, StartupCatalog, StartupParameterSignature,
    };
    use conduit_core::{
        kind_id, port_id, CheckedValueContract, FrontValueContract, FrontValueLocation,
        PortDescriptor, PortDirection, PortTemporal,
    };

    const SOURCE: &str =
        "plot room {\n pool workers: test/worker(size = 2)\n use: test/use(workers)\n}\n";

    fn expand(bound: u32) -> crate::ExpandedCanonicalPlot {
        let mut startup = StartupCatalog::new();
        startup
            .insert(KindSignature {
                kind: "test/use".into(),
                startup_parameters: vec![StartupParameterSignature {
                    name: "workers".into(),
                    value_type: "Pool".into(),
                    default: None,
                }],
            })
            .unwrap();
        startup
            .insert(KindSignature {
                kind: "test/worker".into(),
                startup_parameters: vec![],
            })
            .unwrap();
        let parsed = parse_syntax_document(SOURCE);
        let missing = check_syntax_document(&parsed, &startup).unwrap_err();
        assert_eq!(missing.code, "CND-FRM-028");
        assert!(missing.message.contains("complete checked Fore"));
        let fore = CheckedFront::new(
            vec![],
            vec![],
            vec![PortDescriptor {
                port_id: port_id("result"),
                value_kind: kind_id("value/text"),
                direction: PortDirection::Output,
                temporal: PortTemporal::Flow { closes: true },
                abnormal_kind: None,
            }],
            None,
        )
        .with_value_contracts(vec![FrontValueContract {
            location: FrontValueLocation::Output(port_id("result")),
            contract: CheckedValueContract::new(kind_id("value/text"), bound, vec![]).unwrap(),
        }]);
        startup.insert_fore("test/worker", fore.clone()).unwrap();
        let checked = check_syntax_document(&parsed, &startup).unwrap();
        let mut profiles = ProfileCatalog::new();
        profiles
            .insert(KindProjection {
                kind_id: kind_id("test/use"),
                kind_contract_revision: "test/use@1".into(),
                inputs: vec![],
                outputs: vec![],
                configuration: vec![],
            })
            .unwrap();
        let expanded = expand_canonical_plot(&checked, "room", &profiles).unwrap();
        assert_eq!(expanded.shared_pools[0].member_front, fore);
        expanded.validate_expansion().unwrap();
        expanded
    }

    #[test]
    fn installed_member_value_bounds_survive_checking_and_expansion() {
        let mut small = expand(32);
        let large = expand(64);
        assert_eq!(small.source_document_id, large.source_document_id);
        assert_ne!(small.checked_plot_id, large.checked_plot_id);
        assert_ne!(small.expanded_plot_id, large.expanded_plot_id);
        small.shared_pools[0].member_front = large.shared_pools[0].member_front.clone();
        assert!(small.validate_expansion().is_err());
    }
    #[test]
    fn equivalent_local_and_catalog_members_share_identity_and_local_scope_wins() {
        let source = "plot room {\n pool workers: member(size = 2)\n}\n";
        let local = format!("plot member {{\n}}\n{source}");
        let mut catalog = StartupCatalog::new();
        catalog
            .insert(KindSignature {
                kind: "member".into(),
                startup_parameters: vec![],
            })
            .unwrap();
        let plain = CheckedFront::new(vec![], vec![], vec![], None);
        catalog.insert_fore("member", plain.clone()).unwrap();
        let room = |source: &str, catalog: &StartupCatalog| {
            check_syntax_document(&parse_syntax_document(source), catalog)
                .unwrap()
                .plots
                .into_iter()
                .find(|plot| plot.name == "room")
                .unwrap()
        };
        assert_eq!(
            room(&local, &catalog).checked_plot_id,
            room(source, &catalog).checked_plot_id
        );
        let shaped = format!("plot member (\n >> input: Text\n) {{\n}}\n{source}");
        assert_ne!(room(&shaped, &catalog).pools[0].member_front, plain);
    }
}
