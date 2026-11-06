#![allow(dead_code)]

//! Shared test fixtures.

use std::sync::OnceLock;

use cascades_rs::catalog::Catalog;
use cascades_rs::table::TableId;

/// A catalog holding a fixed set of relation keys, in a fixed order, so
/// every test file agrees on the ids.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut catalog = Catalog::new();
        for name in ["t", "t0", "t1", "t2", "t3", "t9"] {
            catalog.intern_key(name);
        }
        catalog
    })
}

/// The dense id of a test relation.
pub fn tid(name: &str) -> TableId {
    catalog()
        .id_of(name)
        .expect("relation interned in the test catalog")
}
