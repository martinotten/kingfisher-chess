//! Tests for public items without a user.

use super::*;

fn unused(files: &[(&str, &str)]) -> Vec<String> {
    let findings = check_all(files);
    assert!(findings.iter().all(|it| it.rule == "unused-public"));
    let names = findings
        .iter()
        .filter_map(|it| it.message.split('`').nth(1));
    names.map(str::to_owned).collect()
}

#[test]
fn public_items_that_only_tests_use_are_reported() {
    let lib = "pub struct Game;\n\
impl Game {\n    pub fn close(&self) {}\n}\n\
#[cfg(test)]\nmod tests {\n    fn closes() { super::Game.close(); }\n}\n\
#[cfg(test)]\nmod helper;\n";
    let findings = check_all(&[
        ("crates/app/src/lib.rs", lib),
        (
            "crates/app/src/helper.rs",
            "fn help(game: Game) { game.close(); }",
        ),
        (
            "crates/ui/src/lib.rs",
            "use app::Game;\nfn draw(game: &Game) {}",
        ),
    ]);
    let finding = assert_single(&findings, "unused-public", 3);
    assert!(finding.message.contains("`close`"), "{}", finding.message);
    assert_eq!(
        finding.file,
        std::path::PathBuf::from("crates/app/src/lib.rs")
    );
}

#[test]
fn every_kind_of_public_item_needs_a_user() {
    let lib = "pub const C: u8 = 1;\npub static S: u8 = 2;\npub type Alias = u8;\n\
pub struct Unit;\npub enum Choice { One }\npub trait Act {\n    fn act(&self);\n}\n\
pub fn run() {}\nimpl Unit {\n    #[cfg(test)]\n    pub fn probe() {}\n}\n\
pub(crate) fn inner() {}\nfn private() {}\n";
    let expected = ["C", "S", "Alias", "Unit", "Choice", "Act", "act", "run"];
    assert_eq!(unused(&[("crates/app/src/lib.rs", lib)]), expected);
}

#[test]
fn passing_an_item_on_or_naming_it_in_a_comment_is_not_a_use() {
    let files = [
        ("crates/app/src/lib.rs", "pub use run::start;\nmod run;\n"),
        (
            "crates/app/src/run.rs",
            "/// See [`start`].\npub fn start() {}\n",
        ),
    ];
    assert_eq!(unused(&files), ["start"]);
}

#[test]
fn macros_attributes_and_formatted_texts_use_items() {
    let lib = "pub const HOST: &str = \"a\";\npub const PAGE: &str = \"b\";\n\
pub fn listed() {}\npub fn spelled() {}\npub fn called() {}\npub fn grouped() {}\n";
    let user = "#[serde(with = \"app::spelled\")]\nstruct Stored;\n\
fn url() -> String {\n    call!(listed, (grouped));\n    game.called();\n    \
format!(\"{HOST}/games/{PAGE:?}\")\n}\n";
    let files = [
        ("crates/app/src/lib.rs", lib),
        ("crates/ui/src/lib.rs", user),
    ];
    assert_eq!(unused(&files), [""; 0]);
}

#[test]
fn a_sentence_that_contains_a_name_does_not_use_it() {
    let lib = "pub fn start() {}\nconst TEXT: &str = \"please start now\";\n\
fn log() { info!(\"start the {game}\"); }\n";
    assert_eq!(unused(&[("crates/app/src/lib.rs", lib)]), ["start"]);
}

#[test]
fn an_item_of_any_kind_that_is_only_built_for_tests_is_not_a_user() {
    for user in [
        "const FIRST: fn() = start;",
        "static FIRST: fn() = start;",
        "enum Choice { One = start() }",
        "fn run() { start(); }",
        "impl Unit { fn run() { start(); } }",
        "call! { start }",
        "mod inner { fn run() { start(); } }",
        "struct Unit(start);",
        "trait Act { const RUN: fn() = start; }",
        "type Alias = start;",
    ] {
        let lib = |mark| format!("pub fn start() {{}}\n{mark}\n{user}\n");
        let found = |mark| unused(&[("crates/app/src/lib.rs", lib(mark).as_str())]);
        assert_eq!(found(""), [""; 0], "{user}");
        assert_eq!(found("#[cfg(test)]"), ["start"], "{user}");
    }
}
