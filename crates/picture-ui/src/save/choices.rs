use super::*;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Pick {
    Original,
    Last,
    Named(u64),
    Standard([u32; 2]),
    Tag(usize),
}

#[derive(Clone)]
pub(super) struct Choice {
    value: Pick,
    label: SharedString,
}
impl SelectItem for Choice {
    type Value = Pick;
    fn value(&self) -> &Pick {
        &self.value
    }
    fn title(&self) -> SharedString {
        self.label.clone()
    }
}
pub(super) type Options = Vec<Choice>;

pub(super) fn tags(options: &SaveOptions) -> Options {
    options
        .tags
        .iter()
        .flat_map(|paths| paths.entries.iter().enumerate())
        .map(|(i, tag)| Choice {
            value: Pick::Tag(i),
            label: tag.name.clone().into(),
        })
        .collect()
}
pub(super) fn sizes(options: &SaveOptions, original: [u32; 2], cx: &App) -> Options {
    let mut rows = Vec::new();
    let mut add = |value, name: &str, [w, h]: [u32; 2]| {
        rows.push(Choice {
            value,
            label: format!("{name} · {w} × {h}").into(),
        })
    };
    add(Pick::Original, Text::Original.get(cx), original);
    if let Some(last) = options.last_size.filter(|s| acceptable(*s)) {
        add(Pick::Last, Text::Last.get(cx), last)
    }
    if let Some(presets) = options.presets.as_ref() {
        for (id, title, size, _) in named_sizes(presets) {
            add(Pick::Named(id), title, size);
        }
    }
    for (name, size) in [
        ("HD", [1280, 720]),
        ("Full HD", [1920, 1080]),
        ("QHD", [2560, 1440]),
        ("4K UHD", [3840, 2160]),
    ] {
        add(Pick::Standard(size), name, size);
    }
    rows
}
impl SavePreview {
    /// A successful save in a sibling window only changes available choices.
    /// Keep the active dimensions, unit, lock and focus under the user's control.
    pub fn refresh_presets(&mut self, next: CustomPresets, w: &mut Window, cx: &mut Context<Self>) {
        if self.ended || self.options.presets.as_ref() == Some(&next) || !next.valid() {
            return;
        }
        if let Some(Pick::Named(id)) = self.selected
            && !named_sizes(&next).any(|(key, _, size, locked)| {
                key == id
                    && self.dimensions.size() == Some(size)
                    && self.dimensions.locked() == locked
            })
        {
            self.selected = None;
        }
        self.options.presets = Some(next);
        self.refresh_sizes(w, cx);
        cx.notify();
    }

    pub(super) fn refresh_sizes(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.sizes.update(cx, |state, cx| {
            state.set_items(sizes(&self.options, self.dimensions.original(), cx), w, cx);
            if let Some(pick) = self.selected {
                state.set_selected_value(&pick, w, cx)
            } else {
                state.set_selected_index(None, w, cx)
            }
        });
    }
    pub(super) fn choose_size(&mut self, pick: Pick, w: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let result = match pick {
            Pick::Original => Some((self.dimensions.original(), true)),
            Pick::Last => self.options.last_size.map(|size| (size, true)),
            Pick::Named(id) => self
                .options
                .presets
                .as_ref()
                .and_then(|p| named_sizes(p).find(|(key, ..)| *key == id))
                .map(|(_, _, size, locked)| (size, locked)),
            Pick::Standard(s) => Some((s, true)),
            _ => None,
        };
        if let Some((size, locked)) = result
            && self.dimensions.select(size, locked)
        {
            self.selected = Some(pick);
            self.sync_sides(w, cx);
            self.sizes
                .update(cx, |state, cx| state.set_selected_value(&pick, w, cx));
            self.notice = None;
            cx.notify();
        }
    }
    pub(super) fn manage(&mut self, add: bool, cx: &mut Context<Self>) {
        if !self.editable() || self.options.presets.is_none() {
            return;
        }
        let adding = if add {
            let Some([w, h]) = self.dimensions.size() else {
                return;
            };
            Some(CustomPreferences {
                fixed_size: true,
                size: (w, h),
                locked: self.dimensions.locked(),
                ..Default::default()
            })
        } else {
            None
        };
        self.request(Waiting::Presets, SaveEvent::Manage(adding), cx);
    }
}
