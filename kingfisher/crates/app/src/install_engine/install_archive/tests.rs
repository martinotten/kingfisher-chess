//! Archive install behaviour against real zip, tar, gzip and hostile inputs.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;

use crate::allow_network::RequestError;
use crate::install_engine::error::EngineError;
use crate::install_engine::parse_catalog::EngineEntry;
use crate::run_jobs::Cancel;

use super::install_archive;
use super::limit_unpacking::{Budget, MAX_UNPACKED_BYTES, copy_limited};

fn entry(path: &str, url: &str) -> EngineEntry {
    EngineEntry {
        name: "Engine".to_owned(),
        version: "1".to_owned(),
        os: "linux".to_owned(),
        bmi2: false,
        image: None,
        download_url: url.to_owned(),
        path: path.to_owned(),
        elo: None,
        download_size: None,
        checksum: None,
    }
}

fn write_archive(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write archive");
    path
}

fn zip_bytes(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data, mode) in entries {
        let mut options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        if let Some(mode) = mode {
            options = options.unix_permissions(*mode);
        }
        writer.start_file(*name, options).expect("start zip file");
        writer.write_all(data).expect("zip data");
    }
    writer.finish().expect("finish zip").into_inner()
}

fn zip_symlink(name: &str, target: &str) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .add_symlink(name, target, zip::write::SimpleFileOptions::default())
        .expect("symlink");
    writer.finish().expect("finish zip").into_inner()
}

fn tar_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, name, *data)
            .expect("tar entry");
    }
    builder.into_inner().expect("finish tar")
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).expect("gzip write");
    encoder.finish().expect("gzip finish")
}

struct RawTar<'a> {
    name: &'a str,
    data: &'a [u8],
    kind: u8,
    link: &'a str,
}

fn header_field(target: &mut [u8], bytes: &[u8]) {
    let length = bytes.len().min(target.len());
    target[..length].copy_from_slice(&bytes[..length]);
}

fn octal_field(target: &mut [u8], value: u64) {
    let text = format!("{value:011o}\0");
    header_field(target, text.as_bytes());
}

fn raw_tar_header(entry: &RawTar<'_>, size: u64) -> [u8; 512] {
    let mut header = [0u8; 512];
    header_field(&mut header[0..100], entry.name.as_bytes());
    header_field(&mut header[100..108], b"0000644\0");
    octal_field(&mut header[108..116], 0);
    octal_field(&mut header[116..124], 0);
    octal_field(&mut header[124..136], size);
    octal_field(&mut header[136..148], 0);
    header[148..156].fill(b' ');
    header[156] = entry.kind;
    header_field(&mut header[157..257], entry.link.as_bytes());
    header_field(&mut header[257..263], b"ustar\0");
    header_field(&mut header[263..265], b"00");
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    header_field(&mut header[148..156], format!("{sum:06o}\0 ").as_bytes());
    header
}

fn raw_tar(entries: &[RawTar<'_>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for entry in entries {
        bytes.extend_from_slice(&raw_tar_header(entry, entry.data.len() as u64));
        bytes.extend_from_slice(entry.data);
        if !entry.data.len().is_multiple_of(512) {
            bytes.resize(bytes.len() + 512 - entry.data.len() % 512, 0);
        }
    }
    bytes.resize(bytes.len() + 1024, 0);
    bytes
}

fn assert_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn assert_no_leftovers(engines: &Path) {
    let Ok(entries) = fs::read_dir(engines) else {
        return;
    };
    let leftovers: Vec<_> = entries
        .map(|item| item.expect("entry").file_name())
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn zip_tar_and_tar_gz_install_the_catalogue_binary_and_remove_archives() {
    let work = tempfile::tempdir().expect("tempdir");
    let engines = work.path().join("engines");
    let archives = work.path().join("archives");
    fs::create_dir_all(&archives).expect("archives");
    let cases = [
        (
            "engine.zip",
            zip_bytes(&[("top/bin/engine", b"zip body", Some(0o644))]),
        ),
        ("engine.tar", tar_bytes(&[("top/bin/engine", b"tar body")])),
        (
            "engine.tar.gz",
            gzip(&tar_bytes(&[("top/bin/engine", b"gzip body")])),
        ),
    ];
    for (name, bytes) in cases {
        let archive = write_archive(&archives, name, &bytes);
        let url = format!("https://example.test/{name}?download=1#frag");
        let binary = install_archive(
            &archive,
            &entry("top/bin/engine", &url),
            &engines,
            Cancel::new(),
        )
        .expect("install archive");
        assert_eq!(binary, engines.join("top/bin/engine"));
        assert!(binary.is_file());
        assert_executable(&binary);
        assert!(!archive.exists());
        assert_eq!(fs::read_dir(&engines).expect("engines").count(), 1);
        fs::remove_dir_all(&engines).expect("reset engines");
    }
}

#[test]
fn single_component_archive_installs_root_binary_and_removes_staging() {
    let work = tempfile::tempdir().expect("tempdir");
    let engines = work.path().join("engines");
    let archive = write_archive(
        work.path(),
        "single.tar",
        &tar_bytes(&[("engine", b"body")]),
    );
    let binary = install_archive(
        &archive,
        &entry("engine", "https://example.test/single.tar"),
        &engines,
        Cancel::new(),
    )
    .expect("install");
    assert_eq!(binary, engines.join("engine"));
    assert_eq!(fs::read(&binary).expect("binary"), b"body");
    assert!(!archive.exists());
    assert_eq!(fs::read_dir(&engines).expect("engines").count(), 1);
}

#[test]
fn plain_binary_installs_nested_path_sets_exec_bit_and_removes_archive() {
    let work = tempfile::tempdir().expect("tempdir");
    let engines = work.path().join("engines");
    let archive = write_archive(work.path(), "engine", b"plain body");
    let binary = install_archive(
        &archive,
        &entry("vendor/engine", "https://example.test/engine?raw=1"),
        &engines,
        Cancel::new(),
    )
    .expect("install plain");
    assert_eq!(binary, engines.join("vendor/engine"));
    assert_eq!(fs::read(&binary).expect("binary"), b"plain body");
    assert_executable(&binary);
    assert!(!archive.exists());
    assert_eq!(
        fs::read_dir(engines.join("vendor"))
            .expect("vendor")
            .count(),
        1
    );
}

#[test]
fn unsafe_paths_absolute_links_and_wrong_top_folders_are_rejected_cleanly() {
    let work = tempfile::tempdir().expect("tempdir");
    let engines = work.path().join("engines");
    let unsafe_tars = [
        raw_tar(&[RawTar {
            name: "../evil",
            data: b"x",
            kind: b'0',
            link: "",
        }]),
        raw_tar(&[RawTar {
            name: "/abs",
            data: b"x",
            kind: b'0',
            link: "",
        }]),
        raw_tar(&[RawTar {
            name: "top/link",
            data: b"",
            kind: b'2',
            link: "target",
        }]),
        raw_tar(&[RawTar {
            name: "top/hard",
            data: b"",
            kind: b'1',
            link: "top/engine",
        }]),
        raw_tar(&[RawTar {
            name: "other/engine",
            data: b"x",
            kind: b'0',
            link: "",
        }]),
    ];
    for (index, bytes) in unsafe_tars.into_iter().enumerate() {
        let archive = write_archive(work.path(), &format!("unsafe-{index}.tar"), &bytes);
        let result = install_archive(
            &archive,
            &entry("top/engine", "https://example.test/a.tar"),
            &engines,
            Cancel::new(),
        );
        assert_eq!(
            result.unwrap_err(),
            EngineError::UnsafeArchive,
            "case {index}"
        );
        assert!(!archive.exists());
        assert!(!work.path().join("evil").exists());
        assert_no_leftovers(&engines);
    }
    let zip = write_archive(
        work.path(),
        "symlink.zip",
        &zip_symlink("top/link", "target"),
    );
    let result = install_archive(
        &zip,
        &entry("top/engine", "https://example.test/a.zip"),
        &engines,
        Cancel::new(),
    );
    assert_eq!(result.unwrap_err(), EngineError::UnsafeArchive);
    assert_no_leftovers(&engines);
    let bad_entry = write_archive(work.path(), "bad.tar", &tar_bytes(&[("engine", b"x")]));
    let result = install_archive(
        &bad_entry,
        &entry("../engine", "https://example.test/bad.tar"),
        &engines,
        Cancel::new(),
    );
    assert!(matches!(result, Err(EngineError::InvalidInstallPath(path)) if path == "../engine"));
    assert!(!bad_entry.exists());
    assert_no_leftovers(&engines);
}

#[test]
fn too_many_entries_and_oversized_entries_are_rejected_cleanly() {
    let work = tempfile::tempdir().expect("tempdir");
    let engines = work.path().join("engines");
    let mut many = Vec::new();
    for index in 0..=super::limit_unpacking::MAX_ENTRIES {
        let name = format!("many/{index}");
        many.extend_from_slice(&raw_tar_header(
            &RawTar {
                name: &name,
                data: b"",
                kind: b'0',
                link: "",
            },
            0,
        ));
    }
    many.resize(many.len() + 1024, 0);
    let archive = write_archive(work.path(), "many.tar", &many);
    let result = install_archive(
        &archive,
        &entry("many/0", "https://example.test/many.tar"),
        &engines,
        Cancel::new(),
    );
    assert_eq!(result.unwrap_err(), EngineError::ArchiveTooLarge);
    assert!(!archive.exists());
    assert_no_leftovers(&engines);
    let mut huge = raw_tar_header(
        &RawTar {
            name: "engine",
            data: b"",
            kind: b'0',
            link: "",
        },
        MAX_UNPACKED_BYTES + 1,
    )
    .to_vec();
    huge.resize(1024, 0);
    let archive = write_archive(work.path(), "huge.tar", &huge);
    let result = install_archive(
        &archive,
        &entry("engine", "https://example.test/huge.tar"),
        &engines,
        Cancel::new(),
    );
    assert_eq!(result.unwrap_err(), EngineError::ArchiveTooLarge);
    assert!(!archive.exists());
    assert_no_leftovers(&engines);
}

#[test]
fn cancellation_missing_binary_and_existing_target_leave_no_partial_files() {
    let work = tempfile::tempdir().expect("tempdir");
    let engines = work.path().join("engines");
    let archive = write_archive(work.path(), "cancel.tar", &tar_bytes(&[("engine", b"x")]));
    let cancel = Cancel::new();
    cancel.cancel();
    let result = install_archive(
        &archive,
        &entry("engine", "https://example.test/cancel.tar"),
        &engines,
        cancel,
    );
    assert_eq!(
        result.unwrap_err(),
        EngineError::Request(RequestError::Cancelled)
    );
    assert!(!archive.exists());
    assert_no_leftovers(&engines);
    let archive = write_archive(work.path(), "missing.tar", &tar_bytes(&[("other", b"x")]));
    let result = install_archive(
        &archive,
        &entry("engine", "https://example.test/missing.tar"),
        &engines,
        Cancel::new(),
    );
    assert_eq!(
        result.unwrap_err(),
        EngineError::MissingEngineBinary("engine".to_owned())
    );
    assert!(!archive.exists());
    assert_no_leftovers(&engines);
    fs::create_dir_all(engines.join("top")).expect("existing target");
    fs::write(engines.join("top/keep"), b"keep").expect("keep");
    let archive = write_archive(
        work.path(),
        "exists.tar",
        &tar_bytes(&[("top/engine", b"new")]),
    );
    let result = install_archive(
        &archive,
        &entry("top/engine", "https://example.test/exists.tar"),
        &engines,
        Cancel::new(),
    );
    assert_eq!(
        result.unwrap_err(),
        EngineError::AlreadyInstalled(engines.join("top"))
    );
    assert_eq!(fs::read(engines.join("top/keep")).expect("keep"), b"keep");
    assert!(!engines.join("top/engine").exists());
    assert!(!archive.exists());
    assert_eq!(fs::read_dir(&engines).expect("engines").count(), 1);
}

#[test]
fn a_reader_cancelled_mid_copy_stops_and_keeps_the_byte_budget() {
    let cancel = Cancel::new();
    let mut budget = Budget::new(cancel.clone());
    struct Cancelling<'a> {
        cancel: &'a Cancel,
        first: bool,
    }
    impl Read for Cancelling<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            if self.first {
                self.first = false;
                self.cancel.cancel();
            }
            out[..4].fill(b'x');
            Ok(4)
        }
    }
    let mut output = Vec::new();
    let result = copy_limited(
        Cancelling {
            cancel: &cancel,
            first: true,
        },
        &mut output,
        &mut budget,
        None,
    );
    assert_eq!(result, Err(EngineError::Request(RequestError::Cancelled)));
    assert_eq!(output.len(), 4);
    let mut budget = Budget::new(Cancel::new());
    assert!(budget.check_declared(MAX_UNPACKED_BYTES).is_ok());
    assert_eq!(
        budget.check_declared(MAX_UNPACKED_BYTES + 1),
        Err(EngineError::ArchiveTooLarge)
    );
}
