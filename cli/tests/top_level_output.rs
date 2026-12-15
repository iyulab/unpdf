//! Without a subcommand, the output directory is taken either as the second argument or with
//! `-o`, as `convert` takes it; not both.

use std::path::PathBuf;
use std::process::Command;

fn scratch(tag: &str) -> (PathBuf, PathBuf) {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/latex_resume.pdf");
    let dir = std::env::temp_dir().join(format!("unpdf-top-level-o-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.pdf");
    std::fs::copy(&fixture, &input).expect("the committed fixture must exist");
    (dir, input)
}

#[test]
fn the_output_directory_can_be_given_with_dash_o() {
    let (dir, input) = scratch("flag");
    let out = dir.join("out");
    let status = Command::new(env!("CARGO_BIN_EXE_unpdf"))
        .arg(&input)
        .arg("-o")
        .arg(&out)
        .current_dir(&dir)
        .status()
        .unwrap();
    let wrote = out.join("extract.md").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(status.success(), "{status:?}");
    assert!(wrote, "extract.md must be written into the -o directory");
}

#[test]
fn the_output_directory_given_twice_is_refused() {
    let (dir, input) = scratch("both");
    let output = Command::new(env!("CARGO_BIN_EXE_unpdf"))
        .arg(&input)
        .arg(dir.join("a"))
        .arg("-o")
        .arg(dir.join("b"))
        .current_dir(&dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot be used with"), "{stderr}");
}
