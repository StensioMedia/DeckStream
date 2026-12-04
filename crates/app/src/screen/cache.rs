//! One bounded PNG cache; frames share its encoded images through Arc.
use deckstream_core::runtime::KeyView;
use std::{collections::VecDeque, io, mem, sync::Arc};

const MAX_ENTRIES: usize = 64;
const MAX_BYTES: usize = 128 * 1024;

struct Entry {
    view: KeyView,
    png: Arc<Vec<u8>>,
    bytes: usize,
}

#[derive(Default)]
pub(super) struct RenderCache {
    revision: Option<(u64, u64)>,
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl RenderCache {
    /// Also signals that the existing previous-frame comparison must be invalidated.
    pub fn set_revision(&mut self, layout: u64, icons: u64) -> bool {
        if self.revision == Some((layout, icons)) {
            return false;
        }
        self.revision = Some((layout, icons));
        self.clear();
        true
    }

    pub fn render(
        &mut self,
        view: &KeyView,
        draw: impl FnOnce(&KeyView) -> io::Result<Vec<u8>>,
    ) -> io::Result<Arc<Vec<u8>>> {
        // Static frames already share the previous output; only blink phases recur.
        if !view.blink_enabled || view.progress.is_some() {
            return draw(view).map(Arc::new);
        }
        if let Some(index) = self.entries.iter().position(|entry| entry.view == *view)
            && let Some(entry) = self.entries.remove(index)
        {
            let png = entry.png.clone();
            self.entries.push_back(entry);
            return Ok(png);
        }
        let png = Arc::new(draw(view)?);
        let bytes = memory_cost(view, &png);
        if bytes > MAX_BYTES {
            return Ok(png);
        }
        while self.entries.len() >= MAX_ENTRIES || self.bytes + bytes > MAX_BYTES {
            if let Some(oldest) = self.entries.pop_front() {
                self.bytes -= oldest.bytes;
            } else {
                break;
            }
        }
        self.entries.push_back(Entry {
            view: view.clone(),
            png: png.clone(),
            bytes,
        });
        self.bytes += bytes;
        Ok(png)
    }

    pub fn frame(
        &mut self,
        views: &[KeyView],
        previous: &[KeyView],
        last: &[Arc<Vec<u8>>],
        mut draw: impl FnMut(&KeyView) -> io::Result<Vec<u8>>,
    ) -> io::Result<Vec<Arc<Vec<u8>>>> {
        if !views.iter().any(|view| view.blink_enabled) {
            self.clear();
        }
        views
            .iter()
            .enumerate()
            .map(|(index, view)| {
                if previous.get(index) == Some(view)
                    && let Some(image) = last.get(index)
                {
                    Ok(image.clone())
                } else {
                    self.render(view, &mut draw)
                }
            })
            .collect()
    }

    fn clear(&mut self) {
        self.entries = VecDeque::new();
        self.bytes = 0;
    }
}

fn memory_cost(view: &KeyView, png: &Vec<u8>) -> usize {
    mem::size_of::<Entry>()
        + mem::size_of::<Vec<u8>>()
        + 2 * mem::size_of::<usize>() // Arc reference counts.
        + png.capacity()
        + view.glyph.capacity()
        + view.label.capacity()
        + view.sub.capacity()
        + view.style.capacity()
        + view.icon.as_ref().map_or(0, String::capacity)
}

#[cfg(test)]
mod tests;
