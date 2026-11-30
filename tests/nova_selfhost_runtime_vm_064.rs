use std::{path::Path, process::{Command, Output}};

fn output_text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn run_selfhost(root: &Path, fixture: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("run-selfhost")
        .arg(root.join("selfhost/tests/runtime").join(fixture))
        .current_dir(root)
        .output()
        .expect("execute Nova selfhost VM")
}

#[test]
fn selfhost_vm_executes_scalar_operations_and_rejects_invalid_execution() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let bootstrap = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("bootstrap-selfhost")
        .current_dir(root)
        .output()
        .expect("bootstrap Nova selfhost");
    assert!(bootstrap.status.success(), "bootstrap failed:\n{}", output_text(&bootstrap));

    for (fixture, expected) in [
        ("arithmetic.nova", "7"),
        ("comparison.nova", "true"),
        ("boolean_unary.nova", "true"),
    ] {
        let output = run_selfhost(root, fixture);
        assert!(output.status.success(), "{fixture} failed:\n{}", output_text(&output));
        assert!(output_text(&output).lines().any(|line| line == expected), "{fixture} did not produce {expected}:\n{}", output_text(&output));
    }

    let division = run_selfhost(root, "division_by_zero.nova");
    assert!(!division.status.success(), "division by zero was accepted");
    assert!(output_text(&division).contains("divides by zero"), "unexpected division failure:\n{}", output_text(&division));

    let type_error = run_selfhost(root, "type_error.nova");
    assert!(!type_error.status.success(), "type mismatch was accepted");
    assert!(output_text(&type_error).contains("binary operands have incompatible types"), "unexpected type failure:\n{}", output_text(&type_error));
}
