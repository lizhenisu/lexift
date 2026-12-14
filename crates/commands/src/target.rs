//! A row identifies both an action and the exact version of its input.
use crate::{CommandId, QUIT, Source};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Target {
    pub id: CommandId,
    pub source: Source,
}

impl Target {
    pub const fn new(id: CommandId, source: Source) -> Self {
        Self { id, source }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Selection {
    #[default]
    Empty,
    Chosen(Target),
    // The user must choose again, even if a later reply restores the old ID.
    Invalidated,
}

/// The ordered results and selection of one panel. The owner decides whether
/// the next update is a new search or a background refresh after interaction.
#[derive(Clone, Debug, Default)]
pub struct TargetList {
    items: Vec<Target>,
    selection: Selection,
}

impl TargetList {
    pub fn new(items: Vec<Target>, query: &str) -> Self {
        let mut list = Self::default();
        list.replace(items, query, false);
        list
    }

    pub fn items(&self) -> &[Target] {
        &self.items
    }

    pub fn selected(&self) -> Option<Target> {
        match self.selection {
            Selection::Chosen(target) => Some(target),
            Selection::Empty | Selection::Invalidated => None,
        }
    }

    pub fn selection_invalidated(&self) -> bool {
        self.selection == Selection::Invalidated
    }

    /// Use `preserve` for late results once the user has interacted. A query
    /// that had no matches may acquire its first one. A retired choice must
    /// never silently transfer to another source or version.
    pub fn replace(&mut self, mut items: Vec<Target>, query: &str, preserve: bool) {
        let mut seen = HashSet::new();
        items.retain(|target| seen.insert(*target));
        self.items = items;
        if preserve {
            match self.selection {
                Selection::Chosen(old) if self.items.contains(&old) => return,
                Selection::Chosen(_) | Selection::Invalidated => {
                    self.clear_selection();
                    return;
                }
                Selection::Empty => {}
            }
        }
        let blank = query.trim().is_empty();
        self.selection = self
            .items
            .iter()
            .copied()
            .find(|target| {
                !blank
                    || (target.id != QUIT && !matches!(target.source, Source::SelectionRequest(_)))
            })
            .map_or(Selection::Empty, Selection::Chosen);
    }

    /// Prevent Enter from accepting another object until a deliberate choice.
    pub fn clear_selection(&mut self) {
        self.selection = Selection::Invalidated;
    }

    /// A stale click must neither dispatch nor replace the current selection.
    pub fn select(&mut self, target: Target) -> bool {
        if !self.items.contains(&target) {
            return false;
        }
        self.selection = Selection::Chosen(target);
        true
    }

    /// Wrap through visible rows. With no selection, Down starts at the
    /// first result and Up at the last.
    pub fn step(&mut self, offset: isize) {
        let len = self.items.len();
        if len == 0 || offset == 0 {
            return;
        }
        let start = self
            .selected()
            .and_then(|selected| self.items.iter().position(|item| *item == selected))
            .unwrap_or(if offset > 0 { len - 1 } else { 0 });
        let next = (start + offset.rem_euclid(len as isize) as usize) % len;
        self.selection = Selection::Chosen(self.items[next]);
    }
}
