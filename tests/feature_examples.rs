use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn check_source(source: &str) -> std::process::Output {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path: PathBuf =
        std::env::temp_dir().join(format!("nova-raii-{}-{id}.nova", std::process::id()));
    fs::write(&path, source).expect("write temporary Nova source");
    let output = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&path)
        .output()
        .expect("run Nova compiler");
    let _ = fs::remove_file(path);
    output
}

const PARTIAL_MOVE: &str = r#"
class Resource { id: i32 }
impl Resource { fn drop(self: Resource) -> () { return; } }
struct Pair { left: Resource, right: Resource }
fn consume(value: Resource) -> () { return; }
fn main() -> i32 {
    let pair = new Pair {
        left: new Resource { id: 1 },
        right: new Resource { id: 2 },
    };
    consume(pair.left);
    return 0;
}
"#;

#[test]
fn partial_move_of_struct_field_is_accepted_and_remaining_field_is_dropped() {
    let output = check_source(PARTIAL_MOVE);
    assert!(
        output.status.success(),
        "Nova rejected a supported partial field move:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn use_after_partial_field_move_is_rejected() {
    let source = PARTIAL_MOVE.replace("    return 0;", "    let again = pair.left;\n    return 0;");
    let output = check_source(&source);
    assert!(
        !output.status.success(),
        "Nova accepted a use-after-move field"
    );
    let diagnostic = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        diagnostic.contains("moved field"),
        "unexpected diagnostic: {diagnostic}"
    );
}

#[test]
fn partial_move_from_custom_drop_type_is_rejected() {
    let source = PARTIAL_MOVE.replace(
        "fn consume(value: Resource) -> () { return; }",
        "impl Pair { fn drop(self: Pair) -> () { return; } }\nfn consume(value: Resource) -> () { return; }",
    );
    let output = check_source(&source);
    assert!(
        !output.status.success(),
        "Nova accepted a partial move from a custom Drop type"
    );
    let diagnostic = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        diagnostic.contains("custom destructor"),
        "unexpected diagnostic: {diagnostic}"
    );
}

#[test]
fn moved_field_can_be_reinitialized_before_scope_exit() {
    let source = PARTIAL_MOVE
        .replace("    let pair = new Pair {", "    let mut pair = new Pair {")
        .replace(
            "    return 0;",
            "    pair.left = new Resource { id: 3 };\n    consume(pair.left);\n    return 0;",
        );
    let output = check_source(&source);
    assert!(
        output.status.success(),
        "Nova rejected reinitialization of a moved field:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn borrowing_the_whole_struct_after_a_partial_move_is_rejected() {
    let source = PARTIAL_MOVE.replace("    return 0;", "    let borrowed = &pair;\n    return 0;");
    let output = check_source(&source);
    assert!(
        !output.status.success(),
        "Nova allowed borrowing a partially moved aggregate"
    );
    let diagnostic = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        diagnostic.contains("borrow") && diagnostic.contains("moved"),
        "unexpected diagnostic: {diagnostic}"
    );
}

#[test]
fn mutable_borrow_ends_after_its_last_use() {
    let source = r#"
fn main() -> i32 {
    let mut value: i32 = 1;
    let borrowed: &mut i32 = &mut value;
    *borrowed = 2;
    value = 3;
    return value - 3;
}
"#;
    let output = check_source(source);
    assert!(
        output.status.success(),
        "Nova kept a mutable borrow alive after its last use:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn mutable_borrow_remains_active_while_reference_is_used_later() {
    let source = r#"
fn main() -> i32 {
    let mut value: i32 = 1;
    let borrowed: &mut i32 = &mut value;
    *borrowed = 2;
    value = 3;
    let observed: i32 = *borrowed;
    return observed;
}
"#;
    let output = check_source(source);
    assert!(
        !output.status.success(),
        "Nova allowed mutation while a mutable borrow was still live"
    );
}

#[test]
fn reassigned_reference_releases_its_previous_owner_loan() {
    let source = r#"
fn main() -> i32 {
    let mut first: i32 = 1;
    let mut second: i32 = 2;
    let mut borrowed: &mut i32 = &mut first;
    borrowed = &mut second;
    first = 3;
    *borrowed = 4;
    return first + second - 7;
}
"#;
    let output = check_source(source);
    assert!(
        output.status.success(),
        "Nova kept the old loan alive after reference reassignment:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn reference_join_with_different_owners_preserves_both_origins() {
    let source = r#"
fn main() -> i32 {
    let mut first: i32 = 1;
    let mut second: i32 = 2;
    let mut borrowed: &mut i32 = &mut first;
    let condition: bool = true;
    if condition {
        borrowed = &mut second;
    }
    *borrowed = 3;
    return first + second - 4;
}
"#;
    let output = check_source(source);
    assert!(
        output.status.success(),
        "Nova rejected a conditional reference whose possible origins are tracked:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn joined_reference_keeps_every_possible_owner_borrowed() {
    let source = r#"
fn main() -> i32 {
    let mut first: i32 = 1;
    let mut second: i32 = 2;
    let mut borrowed: &mut i32 = &mut first;
    let condition: bool = true;
    if condition {
        borrowed = &mut second;
    }
    first = 3;
    let observed: i32 = *borrowed;
    return observed;
}
"#;
    let output = check_source(source);
    assert!(
        !output.status.success(),
        "Nova forgot one possible origin after a branch join"
    );
    let diagnostic = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        diagnostic.contains("borrowed"),
        "unexpected diagnostic: {diagnostic}"
    );
}

#[test]
fn conditional_borrows_of_different_owners_are_ignored_when_reference_is_dead() {
    let source = r#"
fn main() -> i32 {
    let mut first: i32 = 1;
    let mut second: i32 = 2;
    let mut borrowed: &mut i32 = &mut first;
    let condition: bool = true;
    if condition {
        borrowed = &mut second;
    }
    first = 3;
    second = 4;
    return first + second - 7;
}
"#;
    let output = check_source(source);
    assert!(
        output.status.success(),
        "Nova retained a dead conditional loan after the join:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
