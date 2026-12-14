//! The About page can request only these fixed destinations.

use std::io::Result;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ProjectLink {
    Project,
    Feedback,
    License,
}

impl ProjectLink {
    pub const fn url(self) -> &'static str {
        match self {
            Self::Project => "https://github.com/lizhenisu/lexift",
            Self::Feedback => "https://github.com/lizhenisu/lexift/issues",
            Self::License => "https://github.com/lizhenisu/lexift/blob/main/LICENSE",
        }
    }

    /// Invoke only on explicit user action, from a background worker.
    /// Success indicates OS handoff. Rendering this page needs no network.
    pub fn open(self) -> Result<()> {
        crate::native::open_link(self)
    }

    #[cfg(any(test, feature = "native-tests"))]
    pub fn open_for_test(self, invoke: impl FnOnce(&'static str) -> Result<()>) -> Result<()> {
        invoke(self.url())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    #[test]
    fn about_links_are_fixed_and_failures_are_retryable() {
        let mut calls = Vec::new();
        for (link, expected) in [
            (ProjectLink::Project, "https://github.com/lizhenisu/lexift"),
            (
                ProjectLink::Feedback,
                "https://github.com/lizhenisu/lexift/issues",
            ),
            (
                ProjectLink::License,
                "https://github.com/lizhenisu/lexift/blob/main/LICENSE",
            ),
        ] {
            assert_eq!(link.url(), expected);
            let err = link
                .open_for_test(|url| {
                    calls.push(url);
                    Err(ErrorKind::PermissionDenied.into())
                })
                .unwrap_err();
            assert_eq!(err.kind(), ErrorKind::PermissionDenied);
            link.open_for_test(|url| {
                calls.push(url);
                Ok(())
            })
            .unwrap();
            assert_eq!(calls, [expected, expected]);
            calls.clear();
        }
    }
}
