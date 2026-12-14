use lexift_commands::{Catalog, Command, CommandId, Source};

/// The highlighted command is a domain identity, never a retained row offset.
pub(super) struct Results {
    ids: Vec<CommandId>,
    selected: Option<CommandId>,
}

impl Results {
    pub(super) fn search(catalog: &Catalog, query: &str) -> Self {
        let ids: Vec<_> = catalog
            .search(query, Source::App)
            .into_iter()
            .map(Command::id)
            .collect();
        Self {
            selected: ids.first().copied(),
            ids,
        }
    }

    pub(super) fn ids(&self) -> &[CommandId] {
        &self.ids
    }

    pub(super) fn selected(&self) -> Option<CommandId> {
        self.selected
    }

    pub(super) fn select(&mut self, id: CommandId) -> bool {
        if !self.ids.contains(&id) {
            return false;
        }
        self.selected = Some(id);
        true
    }

    pub(super) fn step(&mut self, offset: isize) {
        if let Some(ix) = self.ids.iter().position(|id| Some(*id) == self.selected) {
            let next = (ix as isize + offset).rem_euclid(self.ids.len() as isize);
            self.selected = Some(self.ids[next as usize]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_commands::{OPEN_SETTINGS, QUIT, TOGGLE_THEME};

    #[test]
    fn search_rejects_a_click_from_the_previous_frame() {
        let mut results = Results::search(&Catalog::builtins(), "theme");
        assert!(!results.select(OPEN_SETTINGS));
        assert_eq!(results.selected(), Some(TOGGLE_THEME));
        results.step(1);
        assert_eq!(results.selected(), Some(TOGGLE_THEME));
    }

    #[test]
    fn navigation_wraps_and_handles_no_matches() {
        let catalog = Catalog::builtins();
        let mut results = Results::search(&catalog, "");
        assert_eq!(results.selected(), Some(OPEN_SETTINGS));
        results.step(-1);
        assert_eq!(results.selected(), Some(QUIT));
        results.step(1);
        assert_eq!(results.selected(), Some(OPEN_SETTINGS));
        let mut empty = Results::search(&catalog, "unknown command");
        empty.step(1);
        assert_eq!(empty.selected(), None);
    }
}
