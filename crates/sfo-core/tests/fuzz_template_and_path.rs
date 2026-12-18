//! Fuzzing ringan berbasis `proptest` + korpus adversarial untuk parser template
//! dan normalisasi path (T7.5).

use std::path::{Component, Path};

use proptest::prelude::*;
use sfo_core::organizer::sanitize_component;
use sfo_core::safety::normalize_path;
use sfo_core::{check_path_traversal, render_template, TemplateContext, MAX_COMPONENT_BYTES};
use tempfile::TempDir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn fuzz_template_parser_never_panics_and_keeps_bounds(
        template in "\\PC{0,128}",
        name in "\\PC{0,400}",
        category in "\\PC{0,128}",
        ext in "\\PC{0,32}",
    ) {
        let ctx = TemplateContext {
            year: "2026".to_owned(),
            month: "12".to_owned(),
            day: "18".to_owned(),
            ext,
            name,
            category,
        };

        if let Some(rel) = render_template(&template, &ctx) {
            prop_assert!(!rel.is_absolute());
            for comp in rel.components() {
                match comp {
                    Component::Normal(seg) => {
                        let s = seg.to_string_lossy();
                        prop_assert!(!s.is_empty());
                        prop_assert!(s.len() <= MAX_COMPONENT_BYTES);
                        prop_assert!(!s.contains(".."));
                        prop_assert!(!s.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')));
                    }
                    other => prop_assert!(false, "komponen tidak valid lolos: {:?}", other),
                }
            }
        }
    }

    #[test]
    fn fuzz_sanitize_component_strips_controls_and_reserved_names(raw in "\\PC{0,300}") {
        let clean = sanitize_component(&raw);
        prop_assert!(!clean.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')));
        prop_assert!(!clean.ends_with('.'));
        prop_assert!(!clean.ends_with(' '));
    }
}

#[test]
fn adversarial_path_corpus_is_handled_safely() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("SafeRoot");
    std::fs::create_dir_all(&root).unwrap();

    let adversarial = [
        "../outside",
        "../../etc/passwd",
        "..\\..\\Windows\\System32",
        "sub/../../../outside",
        "a//b\\\\c/../../outside",
        "CON",
        "NUL.txt",
        "LPT1.log",
        "\0nullbyte\0",
        "   ...   ",
    ];

    let ctx = TemplateContext {
        year: "2026".to_owned(),
        month: "12".to_owned(),
        day: "18".to_owned(),
        ext: "txt".to_owned(),
        name: "file.txt".to_owned(),
        category: "Dokumen".to_owned(),
    };

    for input in adversarial {
        // Template parser selalu menghasilkan path relatif aman atau None.
        if let Some(rel) = render_template(input, &ctx) {
            assert!(!rel.is_absolute());
            assert!(check_path_traversal(&root, &root.join(rel)).is_ok());
        }
    }

    // Traversal langsung pada `check_path_traversal` selalu diblokir.
    assert!(check_path_traversal(&root, &root.join("../../outside.txt")).is_err());
    assert!(normalize_path(Path::new("")).is_err());
}
