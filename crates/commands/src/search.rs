//! Synchronous matching over registered metadata only. No document content is indexed.
use crate::{Catalog, Command, CommandId, QUIT, Source, Target};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Match {
    Exact,
    Prefix,
    Substring,
    Subsequence,
}

fn score(label: &str, query: &str) -> Option<Match> {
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

// Accept full-width Latin input and standard tone marks against the catalog's
// explicit pinyin spellings. There is no automatic pronunciation inference.
fn fold(ch: char) -> char {
    let ch = match ch {
        '！'..='～' => char::from((ch as u32 - 0xfee0) as u8),
        '　' => ' ',
        _ => ch,
    };
    match ch {
        'ā' | 'á' | 'ǎ' | 'à' => 'a',
        'ē' | 'é' | 'ě' | 'è' => 'e',
        'ī' | 'í' | 'ǐ' | 'ì' => 'i',
        'ō' | 'ó' | 'ǒ' | 'ò' => 'o',
        'ū' | 'ú' | 'ǔ' | 'ù' => 'u',
        'ü' | 'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' => 'v',
        _ => ch,
    }
}

struct Query {
    text: String,
    joined: Option<String>,
}

impl Query {
    fn new(query: &str) -> Self {
        let text: String = query
            .trim()
            .chars()
            .flat_map(char::to_lowercase)
            .map(fold)
            .collect();
        let separator = |c: char| c.is_whitespace() || matches!(c, '\'' | '’');
        let joined = text
            .contains(separator)
            .then(|| text.replace(separator, ""))
            .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphabetic()));
        Self { text, joined }
    }

    fn best_match(&self, command: &Command) -> Option<Match> {
        let mut best = None;
        for name in [command.zh(), command.en()]
            .into_iter()
            .chain(command.aliases().iter().copied())
        {
            let label = name.trim().to_ascii_lowercase();
            // Keep normal English spaces significant. Only a single-word alias
            // can also match separated pinyin syllables or initials.
            let query = match &self.joined {
                Some(joined) if label.bytes().all(|c| c.is_ascii_alphabetic()) => joined,
                _ => &self.text,
            };
            if let Some(rank) = score(&label, query) {
                if rank == Match::Exact {
                    return Some(rank);
                }
                best = Some(best.map_or(rank, |old: Match| old.min(rank)));
            }
        }
        best
    }
}

fn source_order(source: Source) -> u8 {
    match source {
        Source::Selection(_) => 0,
        Source::ClipboardText(_) => 1,
        Source::ClipboardImage(_) => 2,
        Source::App => 3,
        Source::SelectionRequest(_) => 4,
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Order {
    Grouped {
        source: usize,
        quit: bool,
        recent: usize,
    },
    Filtered {
        quality: Match,
        other_source: bool,
        recent: usize,
        source: usize,
    },
}

impl Catalog {
    /// Ranks both languages and aliases regardless of the current display locale.
    pub fn search(&self, query: &str, source: Source) -> Vec<&Command> {
        let query = Query::new(query);
        let available = self.entries().iter().filter(|cmd| cmd.is_available(source));
        if query.text.is_empty() {
            return available.collect();
        }
        let mut ranked = available
            .filter_map(|cmd| query.best_match(cmd).map(|quality| (quality, cmd)))
            .collect::<Vec<_>>();
        ranked.sort_by_key(|&(rank, _)| rank);
        ranked.into_iter().map(|(_, cmd)| cmd).collect()
    }

    /// Search the caller's live sources, including Source::App when applicable.
    /// An empty query groups by source, then recent use. An explicit search
    /// favors match quality, current source, recency and default source order.
    /// History is newest first. Unknown IDs cannot resurrect missing commands.
    pub fn search_targets(
        &self,
        query: &str,
        sources: &[Source],
        preferred: Option<Source>,
        recent: &[CommandId],
    ) -> Vec<Target> {
        let query = Query::new(query);
        let mut unique = Vec::new();
        let has_selection = sources.iter().any(|s| matches!(s, Source::Selection(_)));
        for &source in sources {
            if has_selection && matches!(source, Source::SelectionRequest(_)) {
                continue;
            }
            if !unique.contains(&source) {
                unique.push(source);
            }
        }
        unique.sort_by_key(|source| source_order(*source));
        let mut rows = Vec::new();
        for command in self.entries() {
            let mut applicable = unique
                .iter()
                .copied()
                .enumerate()
                .filter(|&(_, source)| command.is_available(source))
                .peekable();
            if applicable.peek().is_none() {
                continue;
            }
            let quality = if query.text.is_empty() {
                None
            } else if let Some(quality) = query.best_match(command) {
                Some(quality)
            } else {
                continue;
            };
            let id = command.id();
            let recency = recent
                .iter()
                .position(|&used| used == id)
                .unwrap_or(usize::MAX);
            for (ix, source) in applicable {
                let order = match quality {
                    None => Order::Grouped {
                        source: ix,
                        quit: source == Source::App && id == QUIT,
                        recent: recency,
                    },
                    Some(quality) => Order::Filtered {
                        quality,
                        other_source: preferred != Some(source),
                        recent: recency,
                        source: ix,
                    },
                };
                rows.push((order, Target::new(id, source)));
            }
        }
        // The stable final tie break is catalog registration order.
        rows.sort_by_key(|&(order, _)| order);
        rows.into_iter().map(|(_, target)| target).collect()
    }
}
