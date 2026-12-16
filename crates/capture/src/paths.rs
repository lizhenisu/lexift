//! Persistent directory shortcuts for the screenshot save window.
use std::path::Path;

/// A destination copied as a local Windows path or as a file URL.
pub struct PastedDestination {
    pub directory: String,
    pub file_name: String,
}

fn drive_path(text: &str) -> bool {
    matches!(text.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

fn unquote(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(text)
}

pub fn looks_like_destination(text: &str) -> bool {
    let text = unquote(text);
    text.get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:"))
        || text.starts_with(['/', '\\'])
        || text.as_bytes().get(1) == Some(&b':')
}

fn legal_component(part: &str) -> bool {
    let base = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !part.is_empty()
        && !part.ends_with(['.', ' '])
        && part.encode_utf16().count() <= 255
        && !part
            .chars()
            .any(|ch| ch.is_control() || "<>:\"/\\|?*".contains(ch))
        && !matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["LPT", "COM"].into_iter().any(|prefix| {
            base.strip_prefix(prefix)
                .is_some_and(|s| s.chars().count() == 1 && "123456789¹²³".contains(s))
        })
}

/// A drive-qualified local path candidate. Existence, drive type and any
/// junctions still need verification by the host before accessing the target.
pub fn local_directory(text: &str) -> bool {
    text.len() <= 128 * 1024
        && drive_path(text)
        && (text.len() == 3 || text[3..].split(['/', '\\']).all(legal_component))
}

/// Parse only local drive destinations. Decode URL escapes per component so an
/// encoded slash cannot become a drive separator or a new path component.
pub fn pasted_destination(text: &str) -> Option<PastedDestination> {
    let text = unquote(text);
    if text.len() > 128 * 1024 {
        return None;
    }
    let url = text
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"));
    let path = if url {
        let (authority, path) = text[7..].split_once('/')?;
        if (!authority.is_empty() && !authority.eq_ignore_ascii_case("localhost"))
            || path.contains(['?', '#', '\\'])
        {
            return None;
        }
        path
    } else {
        text
    };
    if !drive_path(path) {
        return None;
    }
    let mut components = path[3..]
        .split(['/', '\\'])
        .map(|part| {
            let part = if url {
                decode_url_component(part)?
            } else {
                part.to_owned()
            };
            if !legal_component(&part) {
                return None;
            }
            Some(part)
        })
        .collect::<Option<Vec<_>>>()?;
    let file_name = components.pop()?;
    let directory = format!("{}\\{}", &path[..2], components.join("\\"));
    Some(PastedDestination {
        directory,
        file_name,
    })
}

fn decode_url_component(text: &str) -> Option<String> {
    let mut input = text.bytes();
    let mut decoded = Vec::with_capacity(text.len());
    while let Some(byte) = input.next() {
        decoded.push(if byte == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        });
    }
    String::from_utf8(decoded).ok()
}

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tag {
    pub directory: String,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Edit {
    Save { previous: Option<String>, tag: Tag },
    Delete(String),
}

/// Apply an edit against the latest confirmed list, preserving order on rename.
pub fn apply(tags: &mut Vec<Tag>, edit: &Edit) -> Result<(), &'static str> {
    const MISSING: &str = "The path tag no longer exists";
    let find = |directory: &str| {
        tags.iter().position(|tag| {
            tag.directory == directory
                || (cfg!(windows) && tag.directory.eq_ignore_ascii_case(directory))
        })
    };
    match edit {
        Edit::Delete(directory) => {
            let index = find(directory).ok_or(MISSING)?;
            tags.remove(index);
        }
        Edit::Save { previous, tag } => {
            let path = Path::new(&tag.directory);
            let name = tag.name.trim();
            if !path.is_absolute()
                || tag.directory.chars().any(char::is_control)
                || (cfg!(windows) && !local_directory(&tag.directory))
            {
                return Err("Choose a valid folder");
            }
            let folder_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&tag.directory);
            if (name != folder_name && name.chars().count() > 64)
                || name.chars().any(char::is_control)
            {
                return Err("Enter a path tag name with at most 64 characters");
            }
            let index = previous
                .as_deref()
                .map(|path| find(path).ok_or(MISSING))
                .transpose()?;
            if find(&tag.directory).is_some_and(|other| Some(other) != index) {
                return Err("This folder already has a path tag");
            }
            let name = if name.is_empty() { folder_name } else { name };
            let tag = Tag {
                directory: tag.directory.clone(),
                name: name.into(),
            };
            if let Some(index) = index {
                tags[index] = tag;
            } else if tags.len() < 32 {
                tags.push(tag);
            } else {
                return Err("Path tag limit reached");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_file_paste_decodes_unicode_and_keeps_file_and_directory_together() {
        let target = pasted_destination(
            "file://localhost/D:/%E8%B5%84%E6%96%99%20A/%E6%88%AA%E5%9B%BE%23%25.PNG",
        )
        .unwrap();
        assert_eq!(target.directory, "D:\\资料 A");
        assert_eq!(target.file_name, "截图#%.PNG");
        let target = pasted_destination("\"C:\\截图.JPG\"").unwrap();
        assert_eq!(target.directory, "C:\\");
        assert_eq!(target.file_name, "截图.JPG");
        assert!(!looks_like_destination("普通 文件.png"));
        for input in [
            "file://server/C:/image.png",
            "file:///C:/folder/",
            "file:///C:/f/%2Fimage.png",
            "file:///C:/f/%2e%2e/image.png",
            "file:///C:/f/image.png?x",
            "file:///C:/%GG.png",
            "file:///C:/%FF.png",
            "C:\\a\\image.png\r\nC:\\b.png",
            "file:///C:/NUL%00.png",
        ] {
            assert!(looks_like_destination(input));
            assert!(pasted_destination(input).is_none(), "{input:?}");
        }
    }

    #[test]
    fn names_follow_folder_only_when_blank_and_stale_edits_are_rejected() {
        let root = std::env::temp_dir();
        let dir = |part| root.join(part).to_str().unwrap().to_owned();
        let mut tags = Vec::new();
        let save = |previous, directory, name: &str| Edit::Save {
            previous,
            tag: Tag {
                directory,
                name: name.into(),
            },
        };
        let current = dir("参考材料");
        let moved = dir("新目录");
        apply(&mut tags, &save(None, current.clone(), "")).unwrap();
        assert_eq!(tags[0].name, "参考材料");
        assert!(apply(&mut tags, &save(None, current.clone(), "duplicate")).is_err());
        apply(
            &mut tags,
            &save(Some(current.clone()), moved.clone(), "  项目  "),
        )
        .unwrap();
        assert!(
            tags[0]
                == Tag {
                    directory: moved.clone(),
                    name: "项目".into()
                }
        );
        assert!(apply(&mut tags, &Edit::Delete(current)).is_err());
        apply(&mut tags, &Edit::Delete(moved)).unwrap();
        assert!(tags.is_empty());
    }
}
