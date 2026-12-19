//! Accept committed Unicode initials from a keyboard layout or IME.
//! The menu has no editable document or paste action. Composition is transient.
use super::{Match, ROW, TrayMenu};
use gpui_kit::{
    Bounds, ClipboardItem, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window,
    point, px, size,
};
use std::ops::Range;

impl EntityInputHandler for TrayMenu {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.marked.get(range.clone())?;
        *adjusted = Some(range);
        String::from_utf16(text).ok()
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked.len();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then_some(0..self.marked.len())
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked.clear();
    }
    fn paste(&mut self, _: ClipboardItem, _: &mut Window, _: &mut Context<Self>) {}
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked.clear();
        // ASCII accelerators are handled on key-down. A following WM_CHAR
        // must never advance an already-highlighted row a second time.
        if self.ended || !self.focus.is_focused(w) || text.is_ascii() || text.len() > 4 {
            return;
        }
        let mut chars = text.chars();
        let Some(first) = chars.next() else { return };
        if chars.next().is_none()
            && let Some(action) = self.items.mnemonic(first, self.highlight)
        {
            match action {
                Match::Highlight(i) => self.select(i, true, cx),
                Match::Choose(i) => self.choose(i, cx),
            }
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.marked.clear();
        self.marked.extend(text.encode_utf16().take(96));
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let y = px((self.highlight.unwrap_or(0) as i32 * ROW) as f32) + self.scroll.offset().y;
        let dy = y.clamp(px(0.), (bounds.size.height - px(24.)).max(px(0.)));
        Some(Bounds::new(
            bounds.origin + point(px(22.), dy),
            size(px(1.), px(22.)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.marked.len())
    }
}
