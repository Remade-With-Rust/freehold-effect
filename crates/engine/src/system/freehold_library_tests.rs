//! Freehold Effect -4 (the release audit): the Plug-in Library's local catalog never names a file on
//! another computer. Upstream's `file_url_path` took `file:////host/share/x` for the path
//! `//host/share/x`, a UNC path on Windows, so a catalog (or the catalog URL itself) could make the
//! app contact an SMB server. Now a file URL with a host, or whose path is a network, NT (`\??\`) or
//! device path in any spelling, is refused, and the catalog and module reads go through
//! `freehold_files`, which never opens one. Written by brandkit.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use super::{MAX_CATALOG, MAX_MODULE, Source, fetch, file_url_path, source};
use crate::effects::freehold_files as ff;

/// File URLs that name another computer or a device.
const FAR: &[&str] = &[
    "file:////192.0.2.1/share/x.wasm",
    "file://///192.0.2.1/share/x.wasm",
    "file://localhost//192.0.2.1/share/x.wasm",
    "file:///%5C%5C192.0.2.1%5Cshare%5Cx.wasm",
    "file:///%5C/192.0.2.1/share/x.wasm",
    "file:////%3F%3F/UNC/192.0.2.1/share/x.wasm",
    "file:///%5C%3F%3F%5CUNC%5C192.0.2.1%5Cshare%5Cx.wasm",
    "file:////?/UNC/192.0.2.1/share/x.wasm",
    "file:////./UNC/192.0.2.1/share/x.wasm",
    "file://192.0.2.1/share/x.wasm",
];

#[test]
fn a_catalog_naming_another_computer_is_refused_and_nothing_is_opened() {
    // the URL check first: on the old code these became paths, and the fetch below would open them
    for url in FAR {
        assert_eq!(file_url_path(url), None, "{url}");
        assert!(source(url, None).is_err(), "as the catalog: {url}");
        assert!(source(url, Some("file:///C:/Plug-ins/index.json")).is_err(), "named by a local catalog: {url}");
    }
    // and the reads themselves never open one, whatever reaches them
    let tmp = std::env::temp_dir().join(format!("freehold-effect-library-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let catalog = tmp.join("index.json");
    std::fs::write(&catalog, br#"{"schema": 1, "packages": []}"#).unwrap();
    ff::take_seen();
    ff::record(true);
    for p in [r"\\192.0.2.1\share\index.json", "//192.0.2.1/share/index.json", r"\??\UNC\192.0.2.1\share\index.json", r"\\?\UNC\192.0.2.1\share\x.wasm", r"\\.\UNC\192.0.2.1\share\x.wasm"] {
        assert!(fetch(&Source::File(PathBuf::from(p)), MAX_MODULE, &tmp).is_err(), "{p}");
    }
    // a local catalog is still read, and the recorder sees it (so the check above counts)
    let url = format!("file:///{}", catalog.to_string_lossy().replace('\\', "/"));
    let src = source(&url, None).unwrap();
    assert!(fetch(&src, MAX_CATALOG, &tmp).is_ok(), "{url}");
    let seen = ff::take_seen();
    ff::record(false);
    for s in &seen {
        assert!(!s.contains("192.0.2.1") && !s.contains("??"), "opened {s}");
    }
    assert!(seen.iter().any(|s| Path::new(s) == catalog), "{seen:?}");
    let _ = std::fs::remove_dir_all(&tmp);
}
