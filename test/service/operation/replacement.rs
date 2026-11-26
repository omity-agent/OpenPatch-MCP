use super::{assert_contents, id_from, target, undo};
use std::fs;
#[test]
fn multiple_chunks_keep_original_line_positions_when_blank_lines_are_skipped() {
    for newline in ["\n", "\r\n"] {
        let prefix = newline.repeat(32);
        let original = format!(
            "{prefix}定位{newline}alpha  beta{newline}{newline}charlie   delta{newline}尾部{newline}"
        );
        let (_directory, service, target) = target(&original);
        let applied = service.apply(
            &format!(
                "*** Begin Patch\n*** Update File: {}\n@@\n-定位\n+新的定位\n@@\n-alpha beta\n-charlie delta\n+替换内容\n*** End Patch",
                target.display()
            ).replace('\n', newline),
        );
        assert!(applied.succeeded(), "{}", applied.render());
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            format!("{prefix}新的定位{newline}替换内容{newline}尾部{newline}")
        );
        undo(&service, &id_from(&applied.render()));
        assert_eq!(fs::read_to_string(target).unwrap(), original);
    }
}
#[test]
fn failed_chunks_report_numbered_unicode_context_at_file_boundaries() {
    let original = "你好世界，第一段内容 ```\n\n另一个段落，完整内容\n\n末尾段落，最后内容";
    let (_directory, service, target) = target(original);
    let applied = service.apply(&format!(
        "*** Begin Patch\n*** Update File: {}\n@@\n-你好世界，第一段内客 ```\n+replacement\n@@\n-另一个段落，完整内客\n+replacement\n@@\n-另一个段落，完整内客\n-\n-末尾段落，最后内客\n+replacement\n*** End Patch",
        target.display()
    ));
    assert!(!applied.succeeded());
    let rendered = applied.render();
    assert_eq!(rendered.matches("Closest match:").count(), 3, "{rendered}");
    for fragment in [
        "chunk 1 (patch line 3)",
        "chunk 2 (patch line 6)",
        "chunk 3 (patch line 9)",
        "\n````\n1: 你好世界，第一段内容 ```\n2: \n````\n",
        "\n```\n2: \n3: 另一个段落，完整内容\n4: \n```\n",
        "\n```\n2: \n3: 另一个段落，完整内容\n4: \n5: 末尾段落，最后内容\n```\n",
    ] {
        assert!(rendered.contains(fragment), "{rendered}");
    }
    assert_eq!(fs::read_to_string(target).unwrap(), original);
}
#[test]
fn diagnostics_normalize_for_alignment_but_report_original_text() {
    let original = "\u{200B}\n\u{FEFF}рау\tload — “alpha”\nunrelated\n";
    let (_directory, service, path) = target(original);
    let applied = service.replace(
        &path.display().to_string(),
        "pay load - \"alphx\"",
        "changed",
    );
    assert!(!applied.succeeded());
    assert!(applied.render().contains("\u{FEFF}рау\tload — “alpha”"));
    assert_contents(&path, Some(original));
}
