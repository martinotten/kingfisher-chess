use std::fs;

use super::*;
use crate::report_finding::{CheckError, Severity};

const LINE_MARK: &str = concat!("/", "/");
const BLOCK_MARK: &str = concat!("/", "*");

mod find_unused;

/// The examples of the other rules are programs nobody uses.
fn check(files: &[(&str, &str)]) -> Vec<Finding> {
    let mut findings = check_all(files);
    findings.retain(|finding| finding.rule != "unused-public");
    findings
}

fn check_all(files: &[(&str, &str)]) -> Vec<Finding> {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("crates")).unwrap();
    fs::create_dir_all(dir.path().join("checks/src")).unwrap();
    for (path, content) in files {
        let full = dir.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, content).unwrap();
    }
    check_sources(dir.path()).unwrap()
}

fn assert_single<'a>(findings: &'a [Finding], rule: &str, line: usize) -> &'a Finding {
    assert_eq!(findings.len(), 1, "{findings:#?}");
    let finding = findings.first().unwrap();
    assert_eq!(finding.rule, rule);
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(finding.line, Some(line));
    finding
}

#[test]
fn a_file_with_401_counted_lines_reports_the_number() {
    let body = "// filler\n".repeat(401);
    let findings = check(&[("crates/domain/src/lib.rs", &body)]);
    let finding = assert_single(&findings, "file-length", 1);
    assert_eq!(
        finding.file,
        std::path::PathBuf::from("crates/domain/src/lib.rs")
    );
    assert!(finding.message.contains("401"), "{}", finding.message);
}

#[test]
fn a_file_with_400_counted_lines_is_accepted() {
    let body = "// filler\n".repeat(400);
    assert!(check(&[("crates/domain/src/lib.rs", &body)]).is_empty());
}

#[test]
fn test_modules_and_test_only_files_do_not_add_to_the_line_count() {
    let mut lib = String::new();
    for _ in 0..390 {
        lib.push_str("// filler\n");
    }
    lib.push_str("#[cfg(test)]\nmod tests {\n");
    for _ in 0..30 {
        lib.push_str("    // hidden\n");
    }
    lib.push_str("}\nfn visible() {}\n#[cfg(test)]\nmod helper;\n");
    let helper = "// hidden test helper\n".repeat(450);
    let findings = check(&[
        ("crates/domain/src/lib.rs", &lib),
        ("crates/domain/src/helper.rs", &helper),
    ]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn all_item_kinds_are_read_without_findings() {
    let source = "extern crate core;\n\
use std::fmt;\n\
const C: u8 = 1;\n\
static S: u8 = 2;\n\
type Alias = u8;\n\
struct Unit;\n\
enum Choice { One }\n\
union Data { value: u8 }\n\
trait Behaviour {\n\
    const N: u8;\n\
    type Item;\n\
    fn act(&self);\n\
    declare!();\n\
}\n\
trait AliasTrait = Behaviour;\n\
impl Unit {\n\
    const N: u8 = 1;\n\
    type Item = u8;\n\
    fn act(&self) {}\n\
    declare!();\n\
}\n\
extern \"C\" { fn foreign(); }\n\
macro_rules! local { () => {}; }\n\
mod nested {}\n\
#[cfg(test)]\n\
mod hidden {}\n\
fn middle() {}\n\
#[cfg(test)]\n\
impl Unit { fn hidden(&self) {} }\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn public_return_types_with_string_errors_are_reported() {
    let source = "pub fn plain() -> Result<(), String> { Ok(()) }\n\
pub(crate) fn crate_visible(x: u8) -> Result<u8, &str> { Ok(x) }\n\
pub fn nested() -> Option<Result<(), String>> { None }\n\
pub fn qualified() -> std::result::Result<(), String> { Ok(()) }\n\
pub fn future() -> impl std::future::Future<Output = Result<(), String>> { async { Ok(()) } }\n\
pub type Alias = Result<(), &'static str>;\n\
pub trait Runner { fn run(&self) -> Result<(), String>; }\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(
        lines,
        vec![
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
            Some(7)
        ]
    );
    assert!(
        findings
            .iter()
            .all(|finding| finding.rule == "string-error")
    );
    assert!(
        findings
            .iter()
            .all(|finding| finding.severity == Severity::Error)
    );
}

#[test]
fn parenthesized_and_grouped_errors_are_detected() {
    let source = "pub fn paren_string() -> Result<(), (String)> { Ok(()) }\n\
pub fn paren_str() -> Result<(), &(str)> { Ok(()) }\n\
pub fn nested_pair() -> Option<(Result<(), String>, u8)> { None }\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(lines, vec![Some(1), Some(2), Some(3)]);
}

#[test]
fn private_functions_and_typed_errors_are_accepted() {
    let source = "fn private() -> Result<(), String> { Ok(()) }\n\
trait Hidden { fn run(&self) -> Result<(), String>; }\n\
pub fn typed() -> Result<(), MyError> { Ok(()) }\n\
pub fn borrowed() -> Result<(), &'static MyError> { Ok(()) }\n\
pub fn no_result() {}\n\
pub fn bare_result() -> Result { Ok(()) }\n\
pub fn one_arg() -> Result<()> { Ok(()) }\n\
pub fn lifetime_arg() -> Result<'static, String> { todo!() }\n\
pub fn qualified_assoc() -> <Types as Traits>::Assoc { todo!() }\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn suppressions_need_a_substantial_reason() {
    let source = "#![allow(dead_code)]\n\
#[expect(unused_variables)]\n\
fn a() { let x = 1; }\n\
#[allow(dead_code, reason = \"short\")]\n\
fn b() {}\n\
#[allow(dead_code, reason = \"long enough\")]\n\
fn c() {}\n\
#[cfg_attr(target_os = \"linux\", allow(dead_code))]\n\
fn d() {}\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(lines, vec![Some(1), Some(2), Some(4), Some(8)]);
    assert!(findings.iter().all(|finding| finding.rule == "suppression"));
    assert!(
        findings
            .iter()
            .all(|finding| finding.severity == Severity::Error)
    );
}

#[test]
fn malformed_and_non_string_lint_reasons_are_reported() {
    let source = "#[allow]\n\
fn a() {}\n\
#[allow(dead_code, =)]\n\
fn b() {}\n\
#[allow(foo = \"bar\")]\n\
fn c() {}\n\
#[allow(reason = 1 + 2)]\n\
fn d() {}\n\
#[allow(reason = 123)]\n\
fn e() {}\n\
#[cfg_attr = \"ignored\"]\n\
fn f() {}\n\
#[cfg_attr(cond, =)]\n\
fn g() {}\n\
#[mutants::skip]\n\
fn h() {}\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(
        lines,
        vec![Some(1), Some(3), Some(5), Some(7), Some(9), Some(15)]
    );
}

#[test]
fn a_mutation_skip_on_the_first_line_has_no_comment_above() {
    let source = "#[mutants::skip]\npub fn first() {}\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    let finding = assert_single(&findings, "suppression", 1);
    assert!(finding.message.contains("mutants::skip"));
}

#[test]
fn mutation_skips_need_a_comment_directly_above() {
    let source = "pub fn a() {}\n\
// explains why the mutant is skipped\n\
#[mutants::skip]\n\
pub fn b() {}\n\
#[mutants::skip]\n\
pub fn c() {}\n\
// separated by a blank line\n\
\n\
#[mutants::skip]\n\
pub fn d() {}\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(lines, vec![Some(5), Some(9)]);
    assert!(findings.iter().all(|finding| finding.rule == "suppression"));
}

#[test]
fn comments_mentioning_the_old_stack_are_reported() {
    let source = format!(
        "{LINE_MARK} built with Tauri\n{LINE_MARK}/ ported from React\n{BLOCK_MARK} nested {BLOCK_MARK} react */ TAURI */\n{BLOCK_MARK}\n * block comment mentions Tauri\n */\nfn main() {{}}\n"
    );
    let findings = check(&[("crates/domain/src/lib.rs", &source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(lines, vec![Some(1), Some(2), Some(3), Some(3), Some(5)]);
    assert!(findings.iter().all(|finding| finding.rule == "old-app"));
}

#[test]
fn both_comment_markers_are_searched_on_the_same_line() {
    let source = format!(
        "{LINE_MARK} React and {BLOCK_MARK} Tauri */\nfn main() {{ {LINE_MARK} React {BLOCK_MARK} Tauri */\n}}\n"
    );
    let findings = check(&[("crates/domain/src/lib.rs", &source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(lines, vec![Some(1), Some(1), Some(2), Some(2)]);
}

#[test]
fn strings_and_longer_words_do_not_mention_the_old_stack() {
    let source = "// reactive and TauriApp are whole-word misses\n\
fn main() {\n\
    let stack = \"React\";\n\
    let raw = r#\"Tauri\"#;\n\
    let glyph = '/';\n\
    let _ = (stack, raw, glyph);\n\
}\n";
    assert!(check(&[("crates/domain/src/lib.rs", source)]).is_empty());
}

#[test]
fn a_comment_marker_inside_a_string_is_a_known_false_positive() {
    let source = format!("fn main() {{ let url = \"http:{LINE_MARK}Tauri\"; }}\n");
    let findings = check(&[("crates/domain/src/lib.rs", &source)]);
    assert_single(&findings, "old-app", 1);
}

#[test]
fn only_rust_files_below_crate_src_and_checks_src_are_checked() {
    let bad = format!("{LINE_MARK} ported from React\n");
    let findings = check(&[
        ("crates/domain/tests/integration.rs", &bad),
        ("crates/domain/src/lib.rs", &bad),
        ("crates/domain/src/notes.txt", &bad),
        ("crates/domain/src/target/ignored.rs", &bad),
        ("crates/adapters/engine/src/nested/mod.rs", &bad),
        ("checks/src/lib.rs", &bad),
        ("checks/src/target/ignored.rs", &bad),
    ]);
    let files: Vec<_> = findings
        .iter()
        .map(|finding| finding.file.to_string_lossy().replace('\\', "/"))
        .collect();
    assert_eq!(
        files,
        vec![
            "checks/src/lib.rs",
            "crates/adapters/engine/src/nested/mod.rs",
            "crates/domain/src/lib.rs",
        ]
    );
}

#[test]
fn an_empty_crates_folder_still_checks_checks_src() {
    let bad = format!("{LINE_MARK} ported from React\n");
    let findings = check(&[("checks/src/lib.rs", &bad)]);
    assert_single(&findings, "old-app", 1);
}

#[test]
fn missing_crates_or_checks_src_folders_are_read_errors() {
    let dir = tempfile::tempdir().unwrap();
    let checks_src = dir.path().join("checks/src");
    fs::create_dir_all(&checks_src).unwrap();
    fs::write(checks_src.join("lib.rs"), "fn ok() {}\n").unwrap();
    assert!(matches!(
        check_sources(dir.path()),
        Err(CheckError::Read { .. })
    ));
    fs::create_dir_all(dir.path().join("crates")).unwrap();
    fs::remove_dir_all(&checks_src).unwrap();
    assert!(matches!(
        check_sources(dir.path()),
        Err(CheckError::Read { .. })
    ));
}

#[test]
fn plain_modules_inside_test_only_files_are_test_only_too() {
    let filler = "// hidden test helper\n".repeat(450);
    let findings = check(&[
        ("crates/domain/src/lib.rs", "mod foo;\n"),
        ("crates/domain/src/foo.rs", "#[cfg(test)]\nmod tests;\n"),
        ("crates/domain/src/foo/tests.rs", "mod fixtures;\n"),
        ("crates/domain/src/foo/tests/fixtures.rs", "mod deeper;\n"),
        ("crates/domain/src/foo/tests/fixtures/deeper.rs", &filler),
    ]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn test_only_files_follow_nested_module_paths() {
    let filler = "// hidden test helper\n".repeat(450);
    let flow = "#[cfg(test)]\nmod tests;\nmod inner {\n    #[cfg(test)]\n    mod nested;\n}\n\
#[cfg(test)]\nmod outer {\n    mod inner;\n}\n";
    let findings = check(&[
        ("crates/domain/src/lib.rs", "mod flow;\n"),
        ("crates/domain/src/flow.rs", flow),
        ("crates/domain/src/flow/tests.rs", &filler),
        ("crates/domain/src/flow/inner/nested.rs", &filler),
        ("crates/domain/src/flow/outer/inner.rs", &filler),
    ]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn reading_sources_reports_paths_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.rs");
    assert!(matches!(
        super::read_sources::read_sources(dir.path(), &[missing]),
        Err(CheckError::Read { .. })
    ));
    let path = dir.path().join("lib.rs");
    fs::write(&path, "fn ok() {}\n").unwrap();
    let other_root = dir.path().join("other-root");
    let files =
        super::read_sources::read_sources(&other_root, std::slice::from_ref(&path)).unwrap();
    assert_eq!(files.first().unwrap().path, path);
    assert_eq!(files.first().unwrap().relative, path);
}

#[test]
fn unparsable_sources_and_missing_roots_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("crates/domain/src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("lib.rs"), "fn broken(").unwrap();
    fs::create_dir_all(dir.path().join("checks/src")).unwrap();
    assert!(matches!(
        check_sources(dir.path()),
        Err(CheckError::Parse { .. })
    ));
    let missing = dir.path().join("missing");
    assert!(matches!(
        check_sources(&missing),
        Err(CheckError::Read { .. })
    ));
}

#[test]
fn line_count_excludes_cfg_test_exactly_and_keeps_other_attributes() {
    let mut source = "// filler\n".repeat(10);
    source.push_str("#[cfg(test)]\nmod tests {\n    #[cfg(test)]\n    fn helper() {}\n}\n");
    source.push_str(&"// filler\n".repeat(5));
    source.push_str("#[cfg(test)]\nfn other() {}\n");
    source.push_str("#[cfg(unix)]\nfn unix_only() {}\n");
    source.push_str("#[some(test)]\nfn odd() {}\n");
    source.push_str(
        "#[cfg(test)]\n#[allow(dead_code, reason = \"needed for this test\")]\nfn both() {}\n",
    );
    source.push_str(&"// filler\n".repeat(382));
    let findings = check(&[("crates/domain/src/lib.rs", &source)]);
    let finding = assert_single(&findings, "file-length", 1);
    assert!(finding.message.contains("401"), "{}", finding.message);
}

#[test]
fn cfg_test_is_recognised_on_every_item_kind() {
    let marked = "\
#[cfg(test)]
const C: u8 = 1;
#[cfg(test)]
enum E { A }
#[cfg(test)]
extern crate core;
#[cfg(test)]
fn f() {}
#[cfg(test)]
extern \"C\" { fn foreign(); }
#[cfg(test)]
impl Unit {}
#[cfg(test)]
macro_rules! m { () => {}; }
#[cfg(test)]
mod m {}
#[cfg(test)]
static S: u8 = 1;
#[cfg(test)]
struct Unit;
#[cfg(test)]
trait T {}
#[cfg(test)]
trait Ta = T;
#[cfg(test)]
type A = u8;
#[cfg(test)]
union U { a: u8 }
#[cfg(test)]
use std::fmt;
";
    let mut source = "// filler\n".repeat(399);
    source.push_str(marked);
    let findings = check(&[("crates/domain/src/lib.rs", &source)]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn cfg_test_is_recognised_on_every_associated_item_kind() {
    let mut source = "// filler\n".repeat(395);
    source.push_str("struct S;\ntrait T {\n");
    source.push_str("#[cfg(test)]\nconst N: u8 = 1;\n");
    source.push_str("#[cfg(test)]\nfn act(&self);\n");
    source.push_str("#[cfg(test)]\ntype Item = u8;\n");
    source.push_str("#[cfg(test)]\ndeclare!();\n");
    source.push_str("}\nimpl S {\n");
    source.push_str("#[cfg(test)]\nconst N: u8 = 1;\n");
    source.push_str("#[cfg(test)]\nfn act(&self) {}\n");
    source.push_str("#[cfg(test)]\ntype Item = u8;\n");
    source.push_str("#[cfg(test)]\ndeclare!();\n");
    source.push_str("}\n");
    let findings = check(&[("crates/domain/src/lib.rs", &source)]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn impl_methods_and_nested_modules_are_checked() {
    let source = "pub struct Thing;\n\
impl Thing {\n\
    pub fn bad(&self) -> Result<(), String> { Ok(()) }\n\
    fn private(&self) -> Result<(), String> { Ok(()) }\n\
}\n\
mod inner {\n\
    pub fn nested() -> Result<(), String> { Ok(()) }\n\
}\n\
type PrivateAlias = Result<(), String>;\n";
    let findings = check(&[("crates/domain/src/lib.rs", source)]);
    let lines: Vec<Option<usize>> = findings.iter().map(|finding| finding.line).collect();
    assert_eq!(lines, vec![Some(3), Some(7)]);
    assert!(
        findings
            .iter()
            .all(|finding| finding.rule == "string-error")
    );
}

#[test]
fn mutation_skip_accepts_each_comment_style_directly_above() {
    let cases = [
        "// reason\n#[mutants::skip]\npub fn a() {}\n",
        "/* reason */\n#[mutants::skip]\npub fn b() {}\n",
        "/*\n * reason */\n#[mutants::skip]\npub fn c() {}\n",
        "/*\n * reason\n */\n#[mutants::skip]\npub fn d() {}\n",
    ];
    for source in cases {
        let findings = check(&[("crates/domain/src/lib.rs", source)]);
        assert!(findings.is_empty(), "{source}\n{findings:#?}");
    }
}

#[test]
fn plain_modules_in_ordinary_files_are_not_test_only() {
    let filler = "// filler\n".repeat(401);
    let findings = check(&[
        (
            "crates/domain/src/lib.rs",
            "mod ordinary;\n#[cfg(test)]\nmod test_support;\n",
        ),
        ("crates/domain/src/test_support.rs", "// support\n"),
        ("crates/domain/src/ordinary.rs", "mod child;\n"),
        ("crates/domain/src/ordinary/child.rs", &filler),
    ]);
    let finding = assert_single(&findings, "file-length", 1);
    assert_eq!(
        finding.file,
        std::path::PathBuf::from("crates/domain/src/ordinary/child.rs")
    );
}
