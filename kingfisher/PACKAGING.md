# Installers

`crates/desktop/Packager.toml` describes the installers for
[cargo-packager](https://docs.crabnebula.dev/packager/) 0.11.8: an app and a disk image for macOS,
a setup program for Windows, a Debian package and an AppImage for Linux. Pictures, sounds and texts
are part of the program, so a package holds one binary, the icons and the licences.

The package also ties the program to `.pgn` files and to links that begin with `kingfisher-chess://`.
`crates/desktop/tests/package_identity.rs` keeps version, identifier, link scheme and window name the
same in the package and in the program.

## Build one here

From this folder, with `cargo-packager` and `cargo-about` installed:

```sh
cargo build --release --locked -p kingfisher-desktop
cargo about generate --locked --fail -o target/licenses.html about.hbs
cargo packager --release --formats deb --config crates/desktop/Packager.toml
```

`--formats` takes `app,dmg` on macOS, `nsis` on Windows and `deb,appimage` on Linux. The installers
are in `target/packages/`.

## Release

1. Set `version` in `Cargo.toml` and in `crates/desktop/Packager.toml`.
2. Run the tests against the real servers:
   `cargo test --release -p kingfisher-desktop --test live_servers -- --ignored`
3. Push the tag `kingfisher-chess-v<version>`. The workflow `kingfisher-release.yml` builds and
   installs the packages and puts them into a draft release.
4. Try the installers and publish the draft. Only then does “Check for updates” find the version.

The packages are not signed by a known developer yet: macOS asks to allow the program in
System Settings › Privacy & Security, Windows shows SmartScreen. The release notes have to say so.
