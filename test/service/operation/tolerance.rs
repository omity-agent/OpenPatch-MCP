use super::{apply, assert_contents, id_from, target, undo};
#[test]
fn cumulative_rules_match_without_rewriting_unmatched_text() {
    for (left, right) in [
        ("\u{FEFF}  target\u{200B}  ", "target"),
        ("ta\u{200C}\u{200D}\u{2060}\u{202E}rget", "target"),
        ("e\u{034F}\u{0301}", "é"),
        ("⭐\u{FE0F}", "⭐"),
        ("a\tb", "a b"),
        ("a\u{1680}b", "a b"),
        ("Ｆｕｌｌ ﬁ", "Full fi"),
        ("a—“b”", "a-\"b\""),
        ("раураl", "paypal"),
        ("ΑΒΕΙΚΜΝΟΡΤΥΧ", "ABEIKMNOPTYX"),
        ("α", "а"),
        ("β", "ß"),
        ("ё", "ë"),
        ("ό", "ó"),
        ("\u{1100}\u{1161}", "가"),
        ("«alpha»、「beta」。", "\"alpha\",\"beta\"."),
        ("a⸺b⸻c", "a-b-c"),
        (
            "\u{FEFF}  ｐа—“b”\t  c  \n\u{200B}\nlast",
            "pa-\"b\" c\nlast",
        ),
    ] {
        for (original, pattern) in [(left, right), (right, left)] {
            for newline in ["\n", "\r\n"] {
                let contents =
                    format!("untouched\tα\n{original}\ntail\u{200B}\n").replace('\n', newline);
                let (_directory, service, path) = target(&contents);
                let applied = service.replace(&path.display().to_string(), pattern, "changed");
                assert!(applied.succeeded(), "{original:?}: {}", applied.render());
                assert_contents(
                    &path,
                    Some(&format!(
                        "untouched\tα{newline}changed{newline}tail\u{200B}{newline}"
                    )),
                );
                undo(&service, &id_from(&applied.render()));
                assert_contents(&path, Some(&contents));
            }
        }
    }
}
#[test]
fn rules_do_not_introduce_unrelated_equivalences() {
    for (left, right) in [
        ("A", "a"),
        ("O", "0"),
        ("I", "l"),
        ("m", "rn"),
        ("ı", "i"),
        ("a\tb", "ab"),
        ("é", "e"),
        ("a\0b", "ab"),
        ("a", "\u{200B}"),
        ("call (a,b)", "call(a,b)"),
        ("call(\na,\nb\n)", "call(a,b)"),
        ("a + b", "a+b"),
        ("call(\"a , b\")", "call(\"a,b\")"),
        ("x + +y", "x++y"),
        ("value = 1 . 25;", "value=1.25;"),
    ] {
        for (original, pattern) in [(left, right), (right, left)] {
            let (_directory, service, path) = target(original);
            let applied = service.replace(&path.display().to_string(), pattern, "changed");
            assert!(!applied.succeeded(), "{original:?} matched {pattern:?}");
            assert_contents(&path, Some(original));
        }
    }
}
#[test]
fn matching_prefers_lower_risk_layers_then_shorter_distances() {
    for (original, pattern, expected) in [
        ("  x\n  x\n\u{3000}x\n", "x\n", "  x\n  x\nchanged\n"),
        ("a\n\n\nb\na\n\nb\n", "a\nb\n", "a\n\n\nb\nchanged\n"),
        (" target\ntarget\n", "target", " target\nchanged\n"),
        (
            "t\u{200B}arget\n target \n",
            "target",
            "t\u{200B}arget\nchanged\n",
        ),
        ("a\u{1680}b\na\u{200B} b\n", "a b", "a\u{1680}b\nchanged\n"),
        ("a\tb\na\u{1680}b\n", "a b", "a\tb\nchanged\n"),
        ("ａ b\na\tb\n", "a b", "ａ b\nchanged\n"),
        ("Ａ\nA\t\n", "A", "Ａ\nchanged\n"),
        ("a—b\nａ-b\n", "a-b", "a—b\nchanged\n"),
        ("a—b\nc\na-b\n\nc\n", "a-b\nc", "changed\na-b\n\nc\n"),
        ("a  b\nc\na b\n\nc\n", "a b\nc", "a  b\nc\nchanged\n"),
        ("р q\np\tq\n", "p q", "р q\nchanged\n"),
        ("р q\np  q\n", "p q", "р q\nchanged\n"),
        (" target\ntarget \n", "target", " target\nchanged\n"),
        (" café \ncafe\u{0301}\n", "café", " café \nchanged\n"),
        ("call (x)\nсаll(x)\n", "call(x)", "call (x)\nchanged\n"),
        ("same\r\nsame\n", "same\n", "same\r\nchanged\n"),
        ("same\nsame\r\n", "same\r\n", "same\nchanged\r\n"),
        ("same\rsame\r\n", "same\r\n", "same\rchanged\r\n"),
        ("same\r\nsame\r", "same\r", "same\r\nchanged\r"),
        ("same\nsame", "same", "same\nchanged"),
    ] {
        let (_directory, service, path) = target(original);
        let applied = service.replace(&path.display().to_string(), pattern, "changed");
        assert!(applied.succeeded(), "{}", applied.render());
        assert_contents(&path, Some(expected));
    }
}
#[test]
fn tied_best_matches_do_not_select_a_location() {
    for (original, chunk, lines) in [
        ("x\nx\nalready\n", "@@\n-x\n+already", "1 and 2"),
        ("    x\n x\n\tx\n", "@@\n-x\n+new", "2 and 3"),
        ("again\nagain\n", "@@\n-missing\n+again", "1 and 2"),
        ("anchor\nanchor\nold\n", "@@ anchor\n-old\n+new", "1 and 2"),
    ] {
        let (_directory, service, path) = target(original);
        let applied = service.apply(&format!(
            "*** Begin Patch\n*** Update File: {}\n{chunk}\n*** End Patch",
            path.display()
        ));
        let rendered = applied.render();
        assert!(
            !applied.succeeded()
                && rendered.contains(&format!("equally close matches at lines {lines}")),
            "{rendered}"
        );
        assert_contents(&path, Some(original));
    }
}
#[test]
fn context_and_eof_share_the_same_rule_chain() {
    let header = "\u{FEFF}  functiοn\talpha  ";
    for ending in ["\n", "\r\n", "\r"] {
        let original = format!("heading{ending}{header}{ending}old{ending}old{ending}");
        let expected = format!("heading{ending}{header}{ending}old{ending}changed\n");
        let (_directory, service, path) = target(&original);
        let applied = apply(
            &service,
            &format!(
                "*** Update File: {}\n@@ function alpha\n-old\n+changed\n*** End of File",
                path.display()
            ),
        );
        assert_contents(&path, Some(&expected));
        undo(&service, &id_from(&applied));
        assert_contents(&path, Some(&original));
        let overlapping = service.apply(&format!(
            "*** Begin Patch\n*** Update File: {}\n@@\n-old\n+changed\n*** End of File\n@@\n-old\n+again\n*** End of File\n*** End Patch",
            path.display()
        ));
        assert!(!overlapping.succeeded(), "{}", overlapping.render());
        assert_contents(&path, Some(&expected));
    }
}
