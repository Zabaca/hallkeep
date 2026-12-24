use std::process::Command;

#[test]
fn version_is_printed() {
    let out = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        concat!("hallkeep ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn anything_else_fails_and_says_why() {
    let out = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("nothing to run yet"));
}
