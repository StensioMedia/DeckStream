use super::*;
use crate::files::Files;
use std::path::PathBuf;

fn old_layout() -> Value {
    let mut data: Value = serde_json::from_str(FACTORY_LAYOUT).unwrap();
    let original: OriginalAppearance = serde_json::from_str(ORIGINAL).unwrap();
    for page in data["pages"].as_array_mut().unwrap() {
        let Some(keys) = original.get(page["id"].as_str().unwrap()) else {
            continue;
        };
        for (key, appearance) in keys {
            let slot = &mut page["keys"][key.to_string()];
            if let Some(style) = &appearance.style {
                slot["style"] = json!(style);
            }
            if let Some(glyph) = &appearance.glyph {
                slot["glyph"] = json!(glyph);
            }
        }
    }
    data
}

fn test_dir(layout: &Value) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-runs")
        .join(crate::secrets::token().unwrap());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("layout.json"), serde_json::to_vec(layout).unwrap()).unwrap();
    dir
}

fn keys<'a>(layout: &'a mut Value, id: &str) -> &'a mut Value {
    let page = layout["pages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["id"] == id)
        .unwrap();
    &mut page["keys"]
}

#[test]
fn factory_updates_once_and_undo_restores_previous_colors_and_icons() {
    let old = old_layout();
    let dir = test_dir(&old);
    let files = Files::new(dir.clone()).unwrap();
    let new: Value = serde_json::from_slice(&fs::read(dir.join("layout.json")).unwrap()).unwrap();
    assert_eq!(new, serde_json::from_str::<Value>(FACTORY_LAYOUT).unwrap());
    let backup = files.previous().unwrap();
    assert_eq!(
        backup.layout,
        serde_json::from_value::<Layout>(old).unwrap()
    );
    files.save(&files.load().unwrap(), &backup).unwrap();
    assert_eq!(
        Files::new(dir).unwrap().load().unwrap().layout,
        backup.layout
    );
}

#[test]
fn personal_glyph_style_png_and_bindings_survive_independently() {
    let mut old = old_layout();
    let home = keys(&mut old, "hem");
    home["31"]["glyph"] = json!("Min");
    home["31"]["label"] = json!("Pausa");
    home["24"]["icon"] = json!("egen.png");
    home["25"]["action"] = json!({"type":"home"});
    home["16"]["tile"]["expect"] = json!(204);
    keys(&mut old, "system")["1"]["style"] = json!("ask");
    let dir = test_dir(&old);
    let defaults = include_str!("../../../../../assets/defaults/config.json");
    let config = format!("  {defaults}\n");
    fs::write(dir.join("config.json"), &config).unwrap();
    Files::new(dir.clone()).unwrap();
    let new: Value = serde_json::from_slice(&fs::read(dir.join("layout.json")).unwrap()).unwrap();
    let mut expected: Value = serde_json::from_str(FACTORY_LAYOUT).unwrap();
    let defaults = keys(&mut expected, "hem");
    defaults["31"]["glyph"] = json!("Min");
    defaults["31"]["label"] = json!("Pausa");
    for key in ["24", "25", "16"] {
        defaults[key] = keys(&mut old, "hem")[key].clone();
    }
    keys(&mut expected, "system")["1"]["style"] = json!("ask");
    assert_eq!(new, expected);
    assert_eq!(fs::read_to_string(dir.join("config.json")).unwrap(), config);
}

#[test]
fn first_install_and_unrelated_layouts_keep_existing_backup() {
    let dir = test_dir(&json!({"home":"egen","pages":[{"id":"egen","name":"Egen","keys":{}}]}));
    let before = fs::read(dir.join("layout.json")).unwrap();
    let backup = dir.join("backup.json");
    fs::write(&backup, b"existing backup").unwrap();
    Files::new(dir.clone()).unwrap();
    assert_eq!(fs::read(dir.join("layout.json")).unwrap(), before);
    assert_eq!(fs::read(backup).unwrap(), b"existing backup");
    let fresh = dir.join("ny-installation");
    Files::new(fresh.clone()).unwrap();
    assert_eq!(
        fs::read_to_string(fresh.join("layout.json")).unwrap(),
        FACTORY_LAYOUT
    );
    assert!(!fresh.join("backup.json").exists());
}
