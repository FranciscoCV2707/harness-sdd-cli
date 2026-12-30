use super::*;
use clap::Parser;

const KINDS: [Kind; 2] = [Kind::Sdd, Kind::Roblox];

#[test]
fn every_action_has_a_distinct_help_card_in_an_ordered_category() {
    for kind in KINDS {
        let list = entries(kind);
        let mut groups = vec![];
        for (i, entry) in list.iter().enumerate() {
            if groups.last() != Some(&entry.category) {
                groups.push(entry.category);
            }
            for value in [
                entry.name,
                entry.summary,
                entry.how,
                entry.next,
                entry.effect.label(),
                entry.category.name(),
                entry.category.summary(),
            ] {
                assert!(!value.trim().is_empty(), "{kind:?} · {entry:?}");
                assert!(!value.chars().any(char::is_control), "{value}");
            }
            for other in &list[..i] {
                assert_ne!(other.name, entry.name);
                assert_ne!(other.action, entry.action);
                assert_ne!(other.summary, entry.summary);
            }
            assert!(entry.matches(entry.name));
            assert!(entry.name_matches(entry.name));
            assert!(entry.matches(entry.category.name()));
        }
        assert_eq!(groups, CATEGORIES);
    }
}

#[test]
fn recommendations_are_valid_cli_commands_or_searchable_panel_actions() {
    for kind in KINDS {
        for entry in entries(kind) {
            let command = entry.command();
            if command.starts_with("harness ") {
                crate::Cli::try_parse_from(command.split_ascii_whitespace())
                    .unwrap_or_else(|error| panic!("{command} => {error}"));
            } else if let Some(query) = command.strip_prefix("Panel · Ctrl+K · ") {
                assert!(entry.matches(query));
            } else {
                assert!(matches!(entry.action, Action::Key(_)) && command.starts_with("Atajo · "));
            }
            if let Action::Script(args) = entry.action {
                assert!(entry.matches(&args.join(" ")));
            }
        }
    }
}

#[test]
fn menu_excludes_paid_routes_and_approval_overrides() {
    for kind in KINDS {
        for entry in entries(kind) {
            let (Action::Cli(args) | Action::Script(args)) = entry.action else {
                continue;
            };
            for forbidden in [
                "--execute",
                "--authorized",
                "run",
                "--included",
                "--dispatch",
                "--yes",
            ] {
                assert!(!args.contains(&forbidden), "{args:?}");
            }
        }
    }
}

#[test]
fn first_steps_and_search_match_each_harness() {
    for kind in KINDS {
        let list = entries(kind);
        let find = |query: &str| list.iter().find(|e| e.matches(query)).map(|e| e.action);
        assert_eq!(list[0].action, Action::Key('?'));
        assert_eq!(find("deps"), Some(Action::Cli(&["deps"])));
        assert_eq!(
            find("deps --install"),
            Some(Action::Cli(&["deps", "--install"]))
        );
        assert_eq!(
            find("deps --tools"),
            (kind == Kind::Roblox).then_some(Action::Cli(&["deps", "--install", "--tools"]))
        );
        assert_eq!(find("roles"), Some(Action::Cli(&["roles", "list"])));
        assert_eq!(find("  AUDITORIA   local "), Some(Action::Key('f')));
        assert_eq!(find("gamekit compare").is_some(), kind == Kind::Roblox);
        assert_eq!(find("profile lite").is_some(), kind == Kind::Sdd);
        assert!(guide(kind, "xyz-sin-resultados").is_err());
    }
}

#[test]
fn project_checks_use_the_guarded_launcher() {
    let list = entries(Kind::Sdd);
    for args in [["check", "--delivery"], ["check", "--fresh"]] {
        assert!(list
            .iter()
            .any(|entry| matches!(entry.action, Action::Script(cmd) if cmd==args)));
    }
    let resources = list
        .iter()
        .find(|entry| entry.command() == "harness resources")
        .unwrap();
    if cfg!(windows) {
        assert_eq!(resources.action, Action::Cli(&["resources"]));
    } else {
        assert_eq!(resources.action, Action::Script(&["resources"]));
    }
}

#[test]
fn guide_allows_pagers_to_stop_after_one_card() -> anyhow::Result<()> {
    struct Closed;
    impl std::io::Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(print_guide(Kind::Sdd, "requisitos", Closed)?, 0);
    Ok(())
}
