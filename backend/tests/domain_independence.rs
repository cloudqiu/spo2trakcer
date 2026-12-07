//! The domain layer must stay free of HTTP and storage concerns.
//!
//! The domain crate carries no dependency on the transport or the database, and the service
//! keeps the domain's vocabulary behind a re-export. These checks fail the build if that
//! changes.

use std::fs;
use std::path::{Path, PathBuf};

fn domain_crate() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates")
        .join("domain")
}

fn rust_sources(directory: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    let entries = fs::read_dir(directory).expect("the domain crate should have sources");
    for entry in entries {
        let path = entry.expect("a readable entry").path();
        if path.is_dir() {
            sources.extend(rust_sources(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            sources.push(path);
        }
    }
    sources
}

#[test]
fn the_domain_crate_depends_on_neither_http_nor_storage() {
    let manifest =
        fs::read_to_string(domain_crate().join("Cargo.toml")).expect("a readable manifest");
    for forbidden in ["axum", "sqlx", "tokio", "serde"] {
        assert!(
            !manifest.contains(forbidden),
            "the domain crate must not depend on {forbidden}"
        );
    }
}

#[test]
fn the_domain_sources_mention_neither_http_nor_storage() {
    let sources = rust_sources(&domain_crate().join("src"));
    assert!(!sources.is_empty(), "the domain crate should have sources");
    for source in sources {
        let text = fs::read_to_string(&source).expect("a readable source file");
        for forbidden in ["axum::", "sqlx::", "use axum", "use sqlx", "use tokio"] {
            assert!(
                !text.contains(forbidden),
                "{} must not mention {forbidden}",
                source.display()
            );
        }
    }
}
