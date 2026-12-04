use crate::model::Layout;

#[derive(Debug, Clone)]
pub struct Navigation {
    history: Vec<String>,
    current: String,
}

impl Navigation {
    pub fn new(layout: &Layout) -> Self {
        Self {
            history: Vec::new(),
            current: layout.home.clone(),
        }
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn open(&mut self, id: &str, layout: &Layout) -> bool {
        if self.current == id || !layout.pages.iter().any(|page| page.id == id) {
            return false;
        }
        if id == layout.home {
            self.home(layout);
        } else {
            self.history
                .push(std::mem::replace(&mut self.current, id.to_owned()));
        }
        true
    }

    pub fn back(&mut self, layout: &Layout) {
        self.current = self.history.pop().unwrap_or_else(|| layout.home.clone());
    }

    pub fn home(&mut self, layout: &Layout) {
        self.history.clear();
        self.current.clone_from(&layout.home);
    }

    /// Efter en valid filändring kan både nuvarande och tidigare sidor ha tagits bort.
    pub fn reconcile(&mut self, layout: &Layout) {
        let exists = |id: &str| layout.pages.iter().any(|page| page.id == id);
        if exists(&self.current) {
            self.history.retain(|id| exists(id));
        } else {
            self.home(layout);
        }
    }
}
