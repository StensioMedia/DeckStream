use super::{FACTORY_LAYOUT, atomic_write};
use deckstream_core::model::{Button, Config, Layout, validate};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

const MARKER: &str = "factory-appearance-v1.done";
const ORIGINAL: &str = include_str!("original-appearance.json");
type OriginalAppearance = BTreeMap<String, BTreeMap<u8, Appearance>>;

#[derive(Deserialize)]
struct Appearance {
    style: Option<String>,
    glyph: Option<String>,
}

pub(super) fn migrate(root: &Path) -> io::Result<()> {
    let mut marker = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(MARKER))?;
    marker.lock()?;
    if marker.metadata()?.len() > 0 {
        return Ok(());
    }
    update_layout(root)?;
    // En avbruten uppdatering får köras om. En återställd färg efteråt är användarens val.
    marker.write_all(b"1")?;
    marker.sync_all()
}

fn update_layout(root: &Path) -> io::Result<()> {
    let file = root.join("layout.json");
    let original = fs::read(&file)?;
    let current: Layout = serde_json::from_slice(&original)?;
    let factory: Layout = serde_json::from_str(FACTORY_LAYOUT)?;
    let mut raw: Value = serde_json::from_slice(&original)?;
    let original_values: OriginalAppearance = serde_json::from_str(ORIGINAL)?;
    if !apply_appearance(&mut raw, &current, &factory, &original_values) {
        return Ok(());
    }
    let config_file = root.join("config.json");
    let config_bytes = fs::read(&config_file)?;
    let config: Config = serde_json::from_slice(&config_bytes)?;
    let next: Layout = serde_json::from_value(raw.clone())?;
    validate(&next, &config).map_err(io::Error::other)?;
    let backup = json!({
        "layout": serde_json::from_slice::<Value>(&original)?,
        "config": serde_json::from_slice::<Value>(&config_bytes)?,
    });
    if fs::read(&file)? != original || fs::read(config_file)? != config_bytes {
        return Err(io::Error::other(
            "Filerna ändrades under färguppdateringen. Starta igen.",
        ));
    }
    atomic_write(
        &root.join("backup.json"),
        &serde_json::to_vec_pretty(&backup)?,
    )?;
    atomic_write(&file, &serde_json::to_vec_pretty(&raw)?)
}

fn apply_appearance(
    raw: &mut Value,
    current: &Layout,
    factory: &Layout,
    original: &OriginalAppearance,
) -> bool {
    let mut changed = false;
    let Some(pages) = raw["pages"].as_array_mut() else {
        return false;
    };
    for (page_id, keys) in original {
        let Some(saved) = current.page(page_id) else {
            continue;
        };
        let Some(template) = factory.page(page_id) else {
            continue;
        };
        let Some(page) = pages
            .iter_mut()
            .find(|p| p["id"].as_str() == Some(page_id.as_str()))
        else {
            continue;
        };
        for (key, old) in keys {
            let (Some(btn), Some(expected)) = (saved.keys.get(key), template.keys.get(key)) else {
                continue;
            };
            if btn.v2 == expected.v2
                && btn.action == expected.action
                && btn.hold_action == expected.hold_action
                && btn.tile == expected.tile
                && let Some(slot) = page["keys"].get_mut(key.to_string())
            {
                changed |= update_button(slot, old, btn, expected);
            }
        }
    }
    changed
}

fn update_button(slot: &mut Value, old: &Appearance, btn: &Button, expected: &Button) -> bool {
    let mut changed = false;
    if old.style.as_ref() == Some(&btn.style) && btn.style != expected.style {
        slot["style"] = Value::String(expected.style.clone());
        changed = true;
    }
    if btn.icon.is_none() && old.glyph.as_ref() == Some(&btn.glyph) && btn.glyph != expected.glyph {
        slot["glyph"] = Value::String(expected.glyph.clone());
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests;
