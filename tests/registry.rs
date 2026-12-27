//! Publish the gallery without making the CLI or its users depend on shadcn.
//! Regenerate with cargo test --test registry -- --ignored
use copy_any_ui::fonts::{Loader, map_fonts, render_font_css};
use copy_any_ui::motion::{map_motion, render_motion_css};
use copy_any_ui::{DarkMode, KitId, map_theme, render_kit_css, resolve_design};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const REDUCE: &str = "@media (prefers-reduced-motion: reduce)";

// Only read our renderers' line-oriented output, never arbitrary input CSS.
// Retain nested rules (including &:hover and reduced motion) and reject
// unknown syntax or collisions instead of silently dropping declarations.
fn rules(lines: &mut std::str::Lines<'_>, nested: bool) -> Map<String, Value> {
    let mut result = Map::new();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if line.is_empty() || (line.starts_with("/*") && line.ends_with("*/")) {
            continue;
        }
        if line == "}" {
            assert!(nested, "unexpected closing brace");
            return result;
        }
        let (key, value) = if let Some(selector) = line.strip_suffix(" {") {
            (selector, Value::Object(rules(lines, true)))
        } else {
            let (key, value) = line
                .strip_suffix(';')
                .and_then(|s| s.split_once(": "))
                .unwrap_or_else(|| panic!("unexpected generated CSS {line:?}"));
            (key, Value::from(value))
        };
        assert!(result.insert(key.into(), value).is_none(), "duplicate {key}");
    }
    assert!(!nested, "unclosed CSS rule");
    result
}

fn variables(block: &Value) -> Value {
    Value::Object(
        block
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| (key.strip_prefix("--").unwrap().to_owned(), value.clone()))
            .collect(),
    )
}

fn generate() -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let mut entries = Vec::new();
    let mut paths: Vec<_> = fs::read_dir(Path::new(ROOT).join("designs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap();
        let file = path.join("DESIGN.md");
        let design = resolve_design(&fs::read_to_string(&file).unwrap(), Some(&file));
        assert!(design.valid(), "{name}: {:?}", design.findings);
        let theme = map_theme(&design.system);
        let colors = render_kit_css(&theme, KitId::Shadcn, &DarkMode::default());
        let palette = rules(&mut colors.css.lines(), false);
        let fonts = render_font_css(&map_fonts(&design), Loader::Fontsource, true);
        let motion = render_motion_css(&map_motion(&design), true);
        let mut css = Map::new();
        for import in &fonts.imports {
            css.insert(import.strip_suffix(';').unwrap().into(), json!({}));
        }
        let mut tokens = Map::new();
        for sheet in [&fonts.css, &motion] {
            let mut blocks = rules(&mut sheet.lines(), false);
            let theme_vars = blocks.shift_remove("@theme").unwrap();
            tokens.extend(variables(&theme_vars).as_object().unwrap().clone());
            for (key, value) in blocks {
                assert!(css.insert(key.clone(), value).is_none(), "duplicate {key}");
            }
        }
        assert!(css.contains_key(REDUCE) && css.contains_key("html:root"), "{name}");
        let mut item = json!({
            "name": name,
            "type": "registry:theme",
            "title": design.name().unwrap_or(name),
            "description": design.system.description.as_deref().unwrap_or(name)
        });
        entries.push(item.clone());
        item["$schema"] = json!("https://ui.shadcn.com/schema/registry-item.json");
        item["dependencies"] = json!(fonts.packages);
        item["cssVars"] = json!({
            "light": variables(&palette[":root"]),
            "dark": variables(&palette[".dark"]),
            "theme": tokens
        });
        item["css"] = Value::Object(css);
        files.insert(format!("{name}.json"), format!("{item:#}\n"));
    }
    let index = json!({
        "$schema": "https://ui.shadcn.com/schema/registry.json",
        "name": "copy-any-ui",
        "homepage": "https://github.com/poyrazavsever/copy-any-ui",
        "items": entries
    });
    assert!(files.insert("registry.json".into(), format!("{index:#}\n")).is_none());
    files
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect()
}

#[test]
#[ignore = "writes the generated registry"]
fn regenerate() {
    let dir = Path::new(ROOT).join("registry");
    let files = generate();
    fs::create_dir_all(&dir).unwrap();
    for path in json_files(&dir) {
        if !files.contains_key(path.file_name().unwrap().to_str().unwrap()) {
            fs::remove_file(path).unwrap();
        }
    }
    for (name, data) in files {
        fs::write(dir.join(name), data).unwrap();
    }
}

#[test]
fn gallery_is_current() {
    let dir = Path::new(ROOT).join("registry");
    let files = generate();
    for (name, expected) in &files {
        let actual = fs::read_to_string(dir.join(name)).unwrap_or_default();
        assert!(actual == *expected, "regenerate {name} with cargo test --test registry -- --ignored");
    }
    for path in json_files(&dir) {
        assert!(
            files.contains_key(path.file_name().unwrap().to_str().unwrap()),
            "remove stale {}",
            path.display()
        );
    }
}

#[test]
fn harbor_installs_both_modes_fonts_and_accessible_motion() {
    let files = generate();
    let item: Value = serde_json::from_str(&files["harbor.json"]).unwrap();
    let vars = &item["cssVars"];
    for mode in ["light", "dark"] {
        for token in copy_any_ui::theme::COLOR_VARS {
            assert!(vars[mode][token].is_string(), "missing {mode} {token}");
        }
    }
    assert_ne!(vars["light"]["primary"], vars["dark"]["primary"]);
    let css = &item["css"];
    assert!(css["@utility cui-hover"]["&:hover"]["transform"].is_string());
    assert!(css["@utility cui-press"]["&:active"]["transform"].is_string());
    assert!(css["@utility cui-enter"]["animation"].is_string());
    assert_eq!(css["@keyframes cui-enter"]["from"]["opacity"], "0");
    assert_eq!(css[REDUCE][":root"]["--cui-enter-distance"], "0px");
    assert_eq!(css["html:root"]["--font-sans"], vars["theme"]["font-sans"]);
    for dep in item["dependencies"].as_array().unwrap() {
        let prefix = format!("@import \"{}", dep.as_str().unwrap());
        assert!(css.as_object().unwrap().keys().any(|k| k.starts_with(&prefix)));
    }
}
