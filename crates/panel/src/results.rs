use lexift_commands::{Catalog, Source, TargetList};

pub(super) fn initial(catalog: &Catalog, query: &str) -> TargetList {
    TargetList::new(
        catalog.search_targets(query, &[Source::App], None, &[]),
        query,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_commands::{OPEN_SETTINGS, QUIT, TOGGLE_THEME, Target};

    #[test]
    fn search_rejects_a_click_from_the_previous_frame() {
        let mut results = initial(&Catalog::builtins(), "theme");
        assert!(!results.select(Target::new(OPEN_SETTINGS, Source::App)));
        assert_eq!(
            results.selected(),
            Some(Target::new(TOGGLE_THEME, Source::App))
        );
        results.step(1);
        assert_eq!(
            results.selected(),
            Some(Target::new(TOGGLE_THEME, Source::App))
        );
    }

    #[test]
    fn navigation_wraps_and_handles_no_matches() {
        let catalog = Catalog::builtins();
        let mut results = initial(&catalog, "");
        assert_eq!(
            results.selected(),
            Some(Target::new(OPEN_SETTINGS, Source::App))
        );
        results.step(-1);
        assert_eq!(results.selected(), Some(Target::new(QUIT, Source::App)));
        results.step(1);
        assert_eq!(
            results.selected(),
            Some(Target::new(OPEN_SETTINGS, Source::App))
        );
        let mut empty = initial(&catalog, "unknown command");
        empty.step(1);
        assert_eq!(empty.selected(), None);
    }
}
