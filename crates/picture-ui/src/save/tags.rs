use super::*;
impl SavePreview {
    pub(super) fn active_tag(&self) -> Option<usize> {
        let folder = self.options.directory.as_deref()?;
        self.options
            .tags
            .as_ref()?
            .entries
            .iter()
            .position(|row| row.directory.eq_ignore_ascii_case(folder))
    }
    pub(super) fn refresh_tags(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.favourites.update(cx, |state, cx| {
            state.set_items(choices::tags(&self.options), w, cx);
            if let Some(index) = self.active_tag() {
                state.set_selected_value(&Pick::Tag(index), w, cx)
            } else {
                state.set_selected_index(None, w, cx)
            }
        });
    }
    pub(super) fn open_tag(&mut self, existing: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let Some(current) = self.options.tags.as_ref() else {
            return;
        };
        let (previous, name, path) = if existing {
            let Some(tag) = self.active_tag().and_then(|i| current.entries.get(i)) else {
                return;
            };
            (
                Some(tag.directory.clone()),
                tag.name.clone(),
                Some(tag.directory.clone()),
            )
        } else {
            if current.entries.len() >= 32 {
                self.notice = Some(Notice::Caption(Text::TagsFull));
                cx.notify();
                return;
            }
            let default = self
                .active_tag()
                .is_none()
                .then(|| self.options.directory.clone())
                .flatten();
            (None, String::new(), default)
        };
        self.edit = Some(TagDraft {
            previous,
            path,
            deleting: false,
        });
        self.notice = None;
        self.scroll.set_offset(Default::default());
        self.tag_name.update(cx, |field, cx| {
            field.set_value(name, w, cx);
            field.focus(w, cx);
            field.select_all(w, cx);
        });
        cx.notify();
    }
    pub(super) fn remove_tag(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting.is_some() {
            return;
        }
        let Some(previous) = self.edit.as_ref().and_then(|t| t.previous.clone()) else {
            return;
        };
        let view = cx.weak_entity();
        Confirmation::open(
            w,
            cx,
            |cx| Confirmation {
                title: Text::DeleteTitle.get(cx).into(),
                description: Some(Text::DeleteBody.get(cx).into()),
                cancel: L::Cancel.get(cx).into(),
                accept: Text::Remove.get(cx).into(),
                cancel_id: "picture-tag-reject",
                accept_id: "picture-tag-confirm",
                destructive: true,
            },
            move |_, cx| {
                let _ = view.update(cx, |page, cx| {
                    if page.edit.as_ref().and_then(|t| t.previous.as_ref()) == Some(&previous) {
                        page.save_tag(true, cx)
                    }
                });
            },
        );
    }
    pub(super) fn save_tag(&mut self, remove: bool, cx: &mut Context<Self>) {
        if self.waiting.is_some() || self.ended || self.composing(cx) {
            return;
        }
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let Some(current) = self.options.tags.as_ref() else {
            return;
        };
        let change = if remove {
            let Some(previous) = edit.previous.clone() else {
                return;
            };
            paths::Edit::Delete(previous)
        } else {
            let Some(path) = edit.path.clone() else {
                self.notice = Some(Notice::Caption(Text::BadDirectory));
                cx.notify();
                return;
            };
            if current.entries.iter().any(|tag| {
                tag.directory.eq_ignore_ascii_case(&path)
                    && Some(&tag.directory) != edit.previous.as_ref()
            }) {
                self.notice = Some(Notice::Caption(Text::Duplicate));
                cx.notify();
                return;
            }
            let name = self.tag_name.read(cx).value().to_string();
            paths::Edit::Save {
                previous: edit.previous.clone(),
                tag: paths::Tag {
                    directory: path,
                    name,
                },
            }
        };
        let Some(next) = current.changed(&change) else {
            self.notice = Some(Notice::Caption(Text::BadTag));
            cx.notify();
            return;
        };
        edit.deleting = remove;
        self.request(
            Waiting::Tags,
            SaveEvent::Tags {
                expected: current.clone(),
                next,
            },
            cx,
        );
    }
}
