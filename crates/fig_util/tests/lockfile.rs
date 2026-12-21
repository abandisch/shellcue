use std::path::Path;

// No network, TLS or git client may be compiled in.
const BANNED: &[&str] = &[
    "openssl",
    "openssl-sys",
    "native-tls",
    "rustls",
    "rustls-webpki",
    "tokio-rustls",
    "hyper",
    "hyper-util",
    "h2",
    "reqwest",
    "ureq",
    "isahc",
    "curl",
    "curl-sys",
    "surf",
    "attohttpc",
    "git2",
    "libgit2-sys",
    "tempdir",
    "trust-dns-resolver",
    "hickory-resolver",
];

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

fn lockfile() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("reading {}: {err}", path.display()))
}

fn quoted_values<'a>(lock: &'a str, key: &str) -> Vec<&'a str> {
    let prefix = format!("{key} = \"");
    lock.lines()
        .filter_map(|line| line.strip_prefix(prefix.as_str())?.strip_suffix('"'))
        .collect()
}

#[test]
fn lockfile_has_no_banned_crates() {
    let lock = lockfile();
    let names = quoted_values(&lock, "name");
    assert!(names.contains(&"fig_util"), "Cargo.lock was not parsed: fig_util is missing");
    let found: Vec<&str> = names.into_iter().filter(|name| BANNED.contains(name)).collect();
    assert!(found.is_empty(), "banned crates in Cargo.lock: {found:?}");
}

#[test]
fn lockfile_sources_are_crates_io() {
    let lock = lockfile();
    let sources = quoted_values(&lock, "source");
    assert!(!sources.is_empty(), "Cargo.lock was not parsed: no source lines");
    assert_eq!(
        lock.lines().filter(|line| line.starts_with("source = ")).count(),
        sources.len(),
        "unparsed source line in Cargo.lock"
    );
    let foreign: Vec<&str> = sources.into_iter().filter(|source| *source != CRATES_IO).collect();
    assert!(foreign.is_empty(), "sources other than crates.io in Cargo.lock: {foreign:?}");
}
