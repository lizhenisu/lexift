//! Paste is deliberate and reads at most one short, versioned number.
//! A test host never touches the current user's clipboard.
use super::{Profile, ui::DimensionClipboard};
use std::sync::Arc;

#[cfg(not(feature = "native-tests"))]
pub(super) fn reader(_: &Profile) -> Arc<dyn DimensionClipboard> {
    use lexift_platform::clipboard;
    struct Reader;
    impl DimensionClipboard for Reader {
        fn version(&self) -> Option<u32> {
            clipboard::version()
        }
        fn read(&self, stamp: u32) -> Option<String> {
            let value = clipboard::history_text(stamp, 64).ok().flatten()?;
            clipboard::version_matches(stamp, clipboard::version()).then_some(value)
        }
    }
    Arc::new(Reader)
}

#[cfg(feature = "native-tests")]
pub(super) fn reader(profile: &Profile) -> Arc<dyn DimensionClipboard> {
    use super::save::destination::Scope;
    use std::sync::atomic::{AtomicU32, Ordering};
    struct Fixture(Scope, AtomicU32);
    impl DimensionClipboard for Fixture {
        fn version(&self) -> Option<u32> {
            self.0.root.as_ref().map(|_| self.1.load(Ordering::Acquire))
        }
        fn read(&self, _: u32) -> Option<String> {
            let value = match self.0.marker("dimension-paste").ok()?.as_str() {
                "wide" => "２７４",
                "decimal" => "１．５",
                "lines" => "27\r\n4",
                "changed" => {
                    self.1.fetch_add(1, Ordering::Release);
                    "999"
                }
                "delay" => {
                    std::thread::sleep(std::time::Duration::from_millis(900));
                    "800"
                }
                _ => return None,
            };
            Some(value.into())
        }
    }
    Arc::new(Fixture(Scope::new(profile), AtomicU32::new(1)))
}
