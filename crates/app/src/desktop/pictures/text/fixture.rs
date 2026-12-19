//! Fixed, local text pin inputs and zero-length result markers. No native
//! clipboard calls, user-supplied payloads or navigation to external links.
use super::{
    AsyncApp, AtomicBool, Desktop, Destination, Duration, Ordering, save::destination::Scope,
};
use gpui_kit::AppContext as _;
use sha2::{Digest, Sha256};

const SHORT: &str = "  Lexift\r\n中英 🚀\r\nLine 3  ";

impl Desktop {
    pub(in crate::desktop) async fn fixture_text_pin(&self, cx: &mut AsyncApp) -> Option<String> {
        let scope = Scope::new(&self.profile);
        cx.background_spawn(async move {
            scope.validate(scope.root.as_ref()?).ok()?;
            match scope.marker("text-source").ok().as_deref() {
                None => Some(SHORT.to_owned()),
                Some("wrap") => Some(format!(
                    "  https://lexift.invalid/{}?id=42#tail  ",
                    "part-0123456789abcdef/".repeat(19)
                )),
                _ => None,
            }
        })
        .await
    }
}

fn accepted(text: &str) -> Option<&'static str> {
    match text {
        SHORT => Some("text-full"),
        "Lexift" | "中英" | "Line" => Some("text-part"),
        // Independently computed from the original UTF-8 including spaces
        // and line endings. Neither text nor digest is written to disk.
        s if s.len() == 456
            && format!("{:X}", Sha256::digest(s.as_bytes()))
                == "349F94C5375F2456701CF5093AD6BA69F923D63809FECD1531B3C03716519104" =>
        {
            Some("text-wrapped")
        }
        s if s.len() == 65_536
            && format!("{:X}", Sha256::digest(s.as_bytes()))
                == "381B6AD16D314F60C5AD061C30F8EF6A7CC7AA23F66E49EEF76ABBBDA0D809FF" =>
        {
            Some("text-boundary")
        }
        _ => None,
    }
}

pub(super) fn copy(scope: Scope, text: &str, destination: Destination, stop: &AtomicBool) -> bool {
    let Some(phase) = accepted(text) else {
        return false;
    };
    let signal = |name: &str| {
        let Some(root) = &scope.root else {
            return false;
        };
        let path = root.join(name);
        scope.verify(&path).is_ok() && std::fs::File::create_new(path).is_ok()
    };
    let mode = scope.marker("text-copy-delay").ok();
    if let Some(wait @ ("blur" | "close")) = mode.as_deref() {
        if !signal("text-copy-ready") {
            return false;
        }
        for _ in 0..180 {
            if stop.load(Ordering::Acquire) {
                let _ = signal("text-copy-released");
                return false;
            }
            if wait == "blur" && !destination.current(stop) {
                let _ = signal("text-copy-retired");
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    destination.current(stop) && signal(phase)
}

#[cfg(test)]
mod tests {
    use super::{SHORT, accepted};

    #[test]
    fn controlled_text_receiver_never_accepts_reflowed_or_trimmed_content() {
        let original = format!(
            "  https://lexift.invalid/{}?id=42#tail  ",
            "part-0123456789abcdef/".repeat(19)
        );
        assert_eq!(accepted(&original), Some("text-wrapped"));
        assert_eq!(accepted(original.trim()), None);
        assert_eq!(accepted(&original.replace("part-0", "part-\n")), None);
        assert_eq!(accepted(SHORT), Some("text-full"));
        assert_eq!(accepted(&SHORT.replace("\r\n", "\n")), None);
        assert_eq!(accepted(""), None);
    }
}
