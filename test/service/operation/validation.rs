use super::super::{apply::files, model::FileState, store::Transition};
use super::{OperationService, apply, assert_contents, id_from, ids_from, service, undo};
use crate::text::policy::LineEndingOptions;
use std::{fs, path::Path, process::Command};
#[test]
fn exact_validation_only_publishes_unchanged_files() {
    for (original, concurrent) in [
        (Some(format!("{}é-tail", "a".repeat(32 * 1_024))), None),
        (Some("a".repeat(32 * 1_024)), Some("b".repeat(32 * 1_024))),
        (None, Some(String::from("concurrent"))),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("target.txt");
        if let Some(contents) = original {
            fs::write(&path, contents).unwrap();
        }
        let transitions = [Transition {
            path: path.clone(),
            before: files::snapshot(&path, "snapshot failed").unwrap(),
            after: FileState::present(String::from("updated")),
        }];
        if let Some(contents) = concurrent {
            fs::write(&path, &contents).unwrap();
            let error = files::verify(&transitions).unwrap_err();
            assert!(error.to_string().contains("file changed concurrently"));
            assert_eq!(fs::read_to_string(path).unwrap(), contents);
        } else {
            files::verify(&transitions).unwrap();
            files::publish(&transitions).unwrap();
            assert_eq!(fs::read_to_string(path).unwrap(), "updated");
        }
    }
}
const SOURCE_BEFORE: &str = "anchor\nold\nrepeat\r\nrepeat\r\nrepeat\n";
const DESTINATION_AFTER: &str = "anchor\nold\nrepeat\r\nrepeat\r\nlast\n";
#[test]
fn relative_patches_verify_the_source_in_the_process_directory() {
    const WORKER: &str = "OPENPATCH_TEST_PATH_VERIFICATION";
    if std::env::var_os(WORKER).is_some() {
        exercise_relative_patches();
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let working = root.join("working");
    fs::create_dir(&working).unwrap();
    let source = working.join("source.txt");
    let destination = root.join("destination.txt");
    fs::write(&source, SOURCE_BEFORE).unwrap();
    let worker = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "service::operation::tests::validation::relative_patches_verify_the_source_in_the_process_directory",
        ])
        .env(WORKER, "1")
        .current_dir(working)
        .output()
        .unwrap();
    assert!(
        worker.status.success(),
        "{}",
        String::from_utf8_lossy(&worker.stdout)
    );
    assert_contents(&source, None);
    assert_contents(&destination, Some(DESTINATION_AFTER));
    let ids = fs::read_to_string(root.join("ids")).unwrap();
    let undone = service(&directory).undo(&ids.lines().map(str::to_owned).collect::<Vec<_>>());
    assert!(undone.succeeded(), "{}", undone.render());
    assert_contents(&source, Some(SOURCE_BEFORE));
    assert_contents(&destination, None);
}
fn exercise_relative_patches() {
    let service =
        OperationService::open(Path::new("../history.lmdb"), LineEndingOptions::default()).unwrap();
    let source = Path::new("source.txt");
    let reject = |body: &str, reason: &str| {
        let rejected = service.apply(&format!("*** Begin Patch\n{body}\n*** End Patch"));
        let rendered = rejected.render();
        assert!(
            !rejected.succeeded() && rendered.contains(reason),
            "{rendered}"
        );
        assert!(ids_from(&rendered).is_empty(), "{rendered}");
        assert_contents(source, Some(SOURCE_BEFORE));
    };
    reject("*** Add File: new.txt\n+new", "requires an absolute path");
    reject("*** Delete File: source.txt", "requires an absolute path");
    for (update, reason) in [
        ("@@\r\n-repeat\r\n+new", "equally close matches"),
        ("@@ repeat\r\n+new", "equally close matches"),
        ("@@\n-absent\n+old", "exact match"),
        ("@@\n-absent", "exact match"),
        ("@@\n- old\n+new", "exact match"),
        ("@@\r\n-old\r\n+new", "exact match"),
        ("@@ anchor\r\n+new", "exact match"),
        ("@@\n-old\n+new\n@@\n-absent\n+new", "exact match"),
        ("@@\n+new", "requires non-blank old lines"),
        ("*** Move to: new.txt", "requires expected old lines"),
    ] {
        reject(&format!("*** Update File: source.txt\n{update}"), reason);
    }
    assert_contents(Path::new("new.txt"), None);
    let working = std::env::current_dir().unwrap();
    let occupied = working.parent().unwrap().join("occupied.txt");
    let mixed = service.apply(&format!(
        "*** Begin Patch\n*** Add File: {}\n+kept\n*** Update File: source.txt\n*** Move to: ../occupied.txt\n@@\n-old\n+new\n*** End Patch",
        occupied.display()
    ));
    assert!(
        !mixed.succeeded() && mixed.render().contains("already exists"),
        "{}",
        mixed.render()
    );
    assert_contents(source, Some(SOURCE_BEFORE));
    assert_contents(&occupied, Some("kept\n"));
    let without_ending = service.replace("./source.txt", "repeat", "last");
    assert!(!without_ending.succeeded(), "{}", without_ending.render());
    assert_contents(source, Some(SOURCE_BEFORE));
    let replaced = service.replace("./source.txt", "repeat\n", "last");
    assert!(replaced.succeeded(), "{}", replaced.render());
    assert_contents(source, Some(DESTINATION_AFTER));
    undo(&service, &id_from(&replaced.render()));
    let inserted = apply(&service, "*** Update File: source.txt\n@@ anchor\n+repeat");
    assert_contents(
        source,
        Some("anchor\nrepeat\nold\nrepeat\r\nrepeat\r\nrepeat\n"),
    );
    undo(&service, &id_from(&inserted));
    let moved = apply(
        &service,
        "*** Update File: source.txt\n*** Move to: ../destination.txt\n@@\n-repeat\n+last\n*** End of File",
    );
    fs::write("../ids", ids_from(&moved).join("\n")).unwrap();
}
