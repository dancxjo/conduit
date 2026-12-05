//! Explicit standing selection preserves the existing finite default.
use super::{BodyCommand, Cli, Command};
use clap::Parser;

const BASE: [&str; 16] = [
    "conduit",
    "body",
    "member-route",
    "--state-dir",
    "owner-state",
    "--member-credential",
    "member.json",
    "--route-bind",
    "0.0.0.0:8024",
    "--route-url",
    "wss://192.0.2.3:8024",
    "--route-tls-cert",
    "cert.pem",
    "--route-tls-key",
    "key.pem",
    "--authorize-route",
];

#[test]
fn member_route_default_is_finite_and_standing_selection_is_explicit() {
    let finite = Cli::try_parse_from(BASE).unwrap();
    assert!(matches!(
        finite.command,
        Some(Command::Body {
            command: Some(BodyCommand::MemberRoute {
                standing_contact: false,
                ttl_seconds: 600,
                authorize_route: true,
                ..
            })
        })
    ));
    let standing = Cli::try_parse_from(BASE.into_iter().chain(["--standing-contact"])).unwrap();
    assert!(matches!(
        standing.command,
        Some(Command::Body {
            command: Some(BodyCommand::MemberRoute {
                standing_contact: true,
                ttl_seconds: 600,
                authorize_route: true,
                ..
            })
        })
    ));
}

#[test]
fn standing_member_contact_requires_route_authorization_and_finite_encounters() {
    assert!(Cli::try_parse_from(
        BASE[..BASE.len() - 1]
            .iter()
            .copied()
            .chain(["--standing-contact"])
    )
    .is_err());
    for ttl in ["0", "601"] {
        assert!(Cli::try_parse_from(BASE.into_iter().chain([
            "--standing-contact",
            "--ttl-seconds",
            ttl
        ]))
        .is_err());
    }
    let selected =
        Cli::try_parse_from(
            BASE.into_iter()
                .chain(["--standing-contact", "--ttl-seconds", "1"]),
        )
        .unwrap();
    assert!(matches!(
        selected.command,
        Some(Command::Body {
            command: Some(BodyCommand::MemberRoute {
                standing_contact: true,
                ttl_seconds: 1,
                authorize_route: true,
                ..
            })
        })
    ));
}
