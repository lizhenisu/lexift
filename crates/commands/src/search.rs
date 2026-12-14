//! Synchronous matching over registered metadata only. No document content is indexed.
use crate::{Catalog, Command, Source};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Match {
    Exact,
    Prefix,
    Substring,
    Subsequence,
}

fn score(label: &str, query: &str) -> Option<Match> {
    let label = label.to_ascii_lowercase();
    if label == query || label.strip_suffix('…') == Some(query) {
        Some(Match::Exact)
    } else if label.starts_with(query) {
        Some(Match::Prefix)
    } else if label.contains(query) {
        Some(Match::Substring)
    } else {
        let mut remaining = label.chars();
        query
            .chars()
            .all(|c| remaining.by_ref().any(|next| next == c))
            .then_some(Match::Subsequence)
    }
}

impl Catalog {
    /// Ranks both languages and aliases regardless of the current display locale.
    pub fn search(&self, query: &str, source: Source) -> Vec<&Command> {
        let query = query.trim().to_ascii_lowercase();
        let available = self.entries().iter().filter(|cmd| cmd.is_available(source));
        if query.is_empty() {
            return available.collect();
        }
        let mut ranked = available
            .filter_map(|cmd| {
                let best = [cmd.zh(), cmd.en()]
                    .into_iter()
                    .chain(cmd.aliases().iter().copied())
                    .filter_map(|label| score(label, &query))
                    .min()?;
                Some((best, cmd))
            })
            .collect::<Vec<_>>();
        ranked.sort_by_key(|&(rank, _)| rank);
        ranked.into_iter().map(|(_, cmd)| cmd).collect()
    }
}
