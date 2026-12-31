//! The installers name the program as the program names itself.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a missing entry must fail the test"
)]

use std::path::Path;

use kingfisher_app::open_game::LINK_SCHEME;
use kingfisher_desktop::find_data_dir::DATA_FOLDER;
use kingfisher_ui::open_window::APP_ID;

fn package() -> toml::Table {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Packager.toml");
    let text = std::fs::read_to_string(file).unwrap();
    text.parse().unwrap()
}

#[test]
fn version_identifier_and_link_scheme_are_those_of_the_program() {
    let package = package();
    assert_eq!(package["version"].as_str(), Some(env!("CARGO_PKG_VERSION")));
    assert_eq!(package["identifier"].as_str(), Some(DATA_FOLDER));
    let schemes = &package["deep-link-protocols"][0]["schemes"];
    assert_eq!(schemes[0].as_str(), Some(LINK_SCHEME));
}

/// Desktops of Linux find the icon of a window through the entry `<binary>.desktop`.
#[test]
fn a_window_belongs_to_its_desktop_entry() {
    let package = package();
    assert_eq!(package["binaries"][0]["path"].as_str(), Some(APP_ID));
    let built = Path::new(env!("CARGO_BIN_EXE_kingfisher"));
    assert_eq!(
        built.file_stem().and_then(|name| name.to_str()),
        Some(APP_ID)
    );
}

#[test]
fn every_icon_is_there() {
    let package = package();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let icons = package["icons"].as_array().unwrap();
    assert_eq!(icons.len(), 7);
    for icon in icons {
        let icon = icon.as_str().unwrap();
        assert!(folder.join(icon).is_file(), "{icon}");
    }
}
