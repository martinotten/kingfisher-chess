use super::check_hidden_state::check_hidden_state;
use super::check_limits::check_limits;
use super::read_sources::SourceFile;
use crate::report_finding::Finding;

fn rules(source: &str) -> Vec<(&'static str, usize)> {
    let file = parse(source);
    places(check_hidden_state(&file))
}

fn places(findings: Vec<Finding>) -> Vec<(&'static str, usize)> {
    findings
        .into_iter()
        .map(|finding| (finding.rule, finding.line.unwrap()))
        .collect()
}

fn parse(source: &str) -> SourceFile {
    SourceFile {
        path: "crates/app/src/lib.rs".into(),
        relative: "crates/app/src/lib.rs".into(),
        source: source.to_owned(),
        syntax: syn::parse_file(source).unwrap(),
    }
}

#[test]
fn public_reexports_of_foreign_crates_are_reported() {
    let source = "pub use tokio::runtime::Builder as TestBuilder;\n\
pub use shakmaty;\n\
pub use shakmaty as chess;\n\
pub use {gpui::App, self::own::Thing};\n\
pub mod nested { pub use own::Thing; }\n\
mod own;\n";
    let expected = [1, 2, 3, 4, 5].map(|line| ("foreign-export", line));
    assert_eq!(rules(source), expected);
}

#[test]
fn own_reexports_and_private_imports_are_accepted() {
    let source = "mod own;\n\
pub enum Side { White }\n\
pub use own::Thing;\n\
pub use Side::*;\n\
pub use crate::a::B;\n\
pub use self::own::C;\n\
pub use super::d::E;\n\
pub use kingfisher_domain::F;\n\
use tokio::G;\n\
pub(crate) use tokio::H;\n\
#[cfg(test)]\npub use tokio::I;\n\
pub mod nested { mod inner; pub use inner::J; }\n\
pub use own::K;\n";
    assert_eq!(rules(source), []);
}

#[test]
fn hidden_documentation_is_reported_on_every_item() {
    let source = "/// Text (hidden).\n\
#[doc(hidden)]\npub fn a() {}\n\
#[doc = \"hidden\"]\npub struct S {\n    #[doc(hidden)]\n    pub field: u8,\n}\n\
#[doc(alias = \"x\")]\npub fn b() {}\n\
#[allow(hidden)]\npub fn c() {}\n";
    assert_eq!(rules(source), [("hidden-api", 2), ("hidden-api", 6)]);
}

#[test]
fn process_wide_locks_are_reported_even_inside_functions() {
    let source = "static A: Mutex<u8> = Mutex::new(0);\n\
static B: OnceLock<std::sync::RwLock<Vec<u8>>> = OnceLock::new();\n\
fn cache() {\n    static C: OnceLock<Mutex<u8>> = OnceLock::new();\n}\n\
thread_local! { static D: RefCell<u8> = RefCell::new(0); }\n";
    let expected = [1, 2, 4, 6].map(|line| ("global-state", line));
    assert_eq!(rules(source), expected);
}

#[test]
fn constants_counters_and_test_items_are_accepted() {
    let source = "static TABLE: OnceLock<Table> = OnceLock::new();\n\
static NEXT: AtomicU64 = AtomicU64::new(0);\n\
struct Owner { lock: Mutex<u8> }\n\
other_macro! { x }\n\
#[cfg(test)]\nstatic E: Mutex<u8> = Mutex::new(0);\n\
#[cfg(test)]\nmod tests { static F: Mutex<u8> = Mutex::new(0); pub use tokio::X; }\n";
    assert_eq!(rules(source), []);
}

#[test]
fn switching_a_limit_off_is_reported_in_every_form() {
    let source = "#![allow(\n    clippy::too_many_lines,\n    clippy::cognitive_complexity,\n    reason = \"long enough\"\n)]\n\
#[expect(clippy::excessive_nesting)]\nfn a() {}\n\
#[cfg_attr(not(test), allow(clippy::too_many_arguments))]\nfn b() {}\n\
mod inner { #[allow(clippy::type_complexity)] fn c() {} }\n";
    let expected = [2, 3, 6, 8, 10].map(|line| ("limit-switched-off", line));
    assert_eq!(places(check_limits(&parse(source))), expected);
}

#[test]
fn other_suppressions_and_tests_keep_their_freedom() {
    let source = "#[allow(clippy::disallowed_methods, reason = \"long enough\")]\nfn a() {}\n\
#[doc = \"x\"]\n#[inline]\n#[derive(too_many_lines)]\nstruct S;\n\
#[cfg(test)]\n#[allow(clippy::too_many_lines)]\nmod tests { #![allow(clippy::too_many_lines)] }\n";
    assert_eq!(places(check_limits(&parse(source))), []);
}
