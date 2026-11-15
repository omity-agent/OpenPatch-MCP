use super::{apply, assert_contents, id_from, target, undo};
use crate::{
    service::cli::{Cli, InputStyle},
    text::policy::{CreateLineEndings, EditLineEndings},
};
use clap::Parser as _;
use std::fs;
#[test]
fn cli_edit_policies_apply_to_both_inputs_and_undo_exact_bytes() {
    let defaults = Cli::try_parse_from(["openpatch"]).unwrap().line_endings;
    assert_eq!(
        (defaults.edit, defaults.create),
        (EditLineEndings::Preserve, CreateLineEndings::Preserve)
    );
    for style in ["general", "openai"] {
        for policy in ["preserve", "lf", "crlf", "original"] {
            let cli =
                Cli::try_parse_from(["openpatch", "--style", style, "--edit-line-endings", policy])
                    .unwrap();
            let (_directory, mut service, target) = target("");
            service.line_endings = cli.line_endings;
            for (original, preserved, inherited) in [
                (
                    "head\r\nold\nstay\rlast\r\n",
                    "head\r\nnew\r\nextra\nstay\rlast\r\n",
                    "head\r\nnew\nextra\nstay\rlast\r\n",
                ),
                ("old\r\nkeep", "new\r\nextra\nkeep", "new\r\nextra\r\nkeep"),
                ("old", "new\r\nextra", "new\nextra"),
                ("old\rkeep\r", "new\r\nextra\nkeep\r", "new\rextra\rkeep\r"),
            ] {
                fs::write(&target, original).unwrap();
                let output = match cli.style {
                    InputStyle::General => service.replace(&target.display().to_string(), "old", "new\r\nextra\n"),
                    InputStyle::Openai => service.apply(&format!("*** Begin Patch\n*** Update File: {}\n@@\n-old\n+new\r\n+extra\n*** End Patch", target.display())),
                };
                assert!(output.succeeded(), "{}", output.render());
                let lf = preserved.replace("\r\n", "\n").replace('\r', "\n");
                let crlf = lf.replace('\n', "\r\n");
                let expected = match policy {
                    "lf" => &lf,
                    "crlf" => &crlf,
                    "original" => inherited,
                    _ => preserved,
                };
                assert_contents(&target, Some(expected));
                undo(&service, &id_from(&output.render()));
                assert_contents(&target, Some(original));
            }
        }
    }
}
#[test]
fn cli_create_policy_controls_additions_and_overwrites() {
    Cli::try_parse_from(["openpatch", "--create-line-endings", "original"]).unwrap_err();
    for (policy, expected) in [
        ("preserve", "one\r\ntwo\nthree\r"),
        ("lf", "one\ntwo\nthree\n"),
        ("crlf", "one\r\ntwo\r\nthree\r\n"),
    ] {
        let cli = Cli::try_parse_from([
            "openpatch",
            "--edit-line-endings",
            "original",
            "--create-line-endings",
            policy,
        ])
        .unwrap();
        let (_directory, mut service, target) = target("displaced\r\n");
        service.line_endings = cli.line_endings;
        for original in [Some("displaced\r\n"), None] {
            if original.is_none() {
                fs::remove_file(&target).unwrap();
            }
            let output = service.apply(&format!(
                "*** Begin Patch\n*** Add File: {}\n+one\r\n+two\n+three\r*** End Patch",
                target.display()
            ));
            assert!(output.succeeded(), "{}", output.render());
            assert_contents(&target, Some(expected));
            undo(&service, &id_from(&output.render()));
            assert_contents(&target, original);
        }
    }
}
#[test]
fn contextual_edits_keep_original_line_endings_after_insertions() {
    for original in [
        "head\r\nold\ncontext\rlast\r\n",
        "head\r\n\r\nold\ncontext\rlast\r\n",
    ] {
        for (policy, expected) in [
            ("preserve", "head\r\nnew\r\nextra\ncontext\rlast\r\n"),
            ("original", "head\r\nnew\nextra\rcontext\rlast\r\n"),
        ] {
            let (_directory, mut service, target) = target(original);
            service.line_endings =
                Cli::try_parse_from(["openpatch", "--edit-line-endings", policy])
                    .unwrap()
                    .line_endings;
            let output = service.apply(&format!("*** Begin Patch\n*** Update File: {}\n@@\n head\n-old\n+new\r\n+extra\n context\n last\n*** End Patch", target.display()));
            assert!(output.succeeded(), "{}", output.render());
            assert_contents(&target, Some(expected));
            undo(&service, &id_from(&output.render()));
            assert_contents(&target, Some(original));
        }
    }
}
#[test]
fn appending_preserves_empty_lines_and_missing_final_newlines() {
    for (original, expected) in [
        ("keep\n\n", "keep\n\nappend\n"),
        ("\n", "\nappend\n"),
        ("", "append"),
    ] {
        let (_directory, service, target) = target(original);
        let output = service.replace(&target.display().to_string(), "", "append");
        assert!(output.succeeded(), "{}", output.render());
        assert_contents(&target, Some(expected));
        undo(&service, &id_from(&output.render()));
        assert_contents(&target, Some(original));
    }
}
#[test]
fn patch_context_keeps_input_line_endings_for_matching() {
    for context in ["@@ anchor\n", "@@\n anchor\n"] {
        let original = "anchor\r\nold\r\nanchor\nold\n";
        let (_directory, service, target) = target(original);
        let applied = apply(
            &service,
            &format!(
                "*** Update File: {}\n{context}-old\n+changed",
                target.display()
            ),
        );
        assert_contents(&target, Some("anchor\r\nold\r\nanchor\nchanged\n"));
        undo(&service, &id_from(&applied));
        assert_contents(&target, Some(original));
    }
}
