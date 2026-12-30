use super::check_hidden_state::check_hidden_state;
use super::read_sources::SourceFile;

fn rules(source: &str) -> Vec<(&'static str, usize)> {
    let file = SourceFile {
        path: "crates/app/src/lib.rs".into(),
        relative: "crates/app/src/lib.rs".into(),
        source: source.to_owned(),
        syntax: syn::parse_file(source).unwrap(),
    };
    check_hidden_state(&file)
        .into_iter()
        .map(|finding| (finding.rule, finding.line.unwrap()))
        .collect()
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
