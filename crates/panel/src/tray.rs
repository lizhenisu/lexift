//! Window-scoped notification menu. The shell provides the anchor and the
//! application supplies a snapshot of eligible commands and effective keys.
use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, TextRun, Window,
    component::{ActiveTheme as _, Icon, h_flex, kbd::Kbd, list::ListItem, v_flex},
    div, font,
    prelude::FluentBuilder as _,
    px,
};
use lexift_commands::{Command, CommandId, Hotkey, QUIT};
use lexift_ui::{Appearance, Language, Msg};

mod text;

const ROW: i32 = 34;
const DIVIDER: i32 = 9;
const INSET: i32 = 7;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    Panel,
    Run(CommandId),
    Cancel,
    Dismiss,
}

struct Row {
    id: SharedString,
    action: Choice,
    title: &'static str,
    icon: &'static str,
    shortcut: Option<SharedString>,
    divider: bool,
}

/// No provider callbacks or source contents are held while the menu is open.
pub struct Items(Vec<Row>);
impl Items {
    pub fn new(lang: Language, key: Option<Hotkey>) -> Self {
        Self(vec![Row {
            id: "tray-panel".into(),
            action: Choice::Panel,
            title: lang.label(Msg::OpenPanel),
            icon: "panel-top",
            shortcut: key.map(|v| v.to_string().into()),
            divider: false,
        }])
    }
    pub fn push(&mut self, lang: Language, cmd: &Command, key: Option<Hotkey>, divider: bool) {
        let action = Choice::Run(cmd.id());
        if self.0.iter().any(|r| r.action == action) {
            return;
        }
        self.0.push(Row {
            id: format!("tray-{}", cmd.id().as_str()).into(),
            action,
            title: lang.text(cmd.zh(), cmd.en()),
            icon: cmd.icon(),
            shortcut: key.map(|v| v.to_string().into()),
            divider,
        });
    }
    pub fn height(&self) -> i32 {
        2 * INSET
            + self
                .0
                .iter()
                .map(|r| ROW + if r.divider { DIVIDER } else { 0 })
                .sum::<i32>()
    }
    pub fn width(&self, w: &Window, cx: &App) -> i32 {
        let measure = |text: SharedString, size: f32| {
            let run = TextRun {
                len: text.len(),
                font: font(cx.theme().font_family.clone()),
                color: cx.theme().foreground,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            w.text_system()
                .shape_line(text, px(size), &[run], None)
                .width
                .as_f32()
        };
        let longest = self
            .0
            .iter()
            .map(|row| {
                let label = measure(row.title.into(), 14.);
                let keys = row
                    .shortcut
                    .as_ref()
                    .map_or(0., |key| measure(key.clone(), 13.) + 32.);
                (label + keys + 76.).ceil() as i32
            })
            .max()
            .unwrap_or(0);
        longest.clamp(264, 480)
    }
    fn mnemonic(&self, typed: char, selected: Option<usize>) -> Option<Match> {
        let wanted = typed.to_lowercase();
        let matches = |i: usize| {
            self.0[i]
                .title
                .chars()
                .next()
                .is_some_and(|c| c.to_lowercase().eq(wanted.clone()))
        };
        let n = self.0.len();
        let start = selected.map_or(0, |i| (i + 1) % n);
        let mut found = (0..n)
            .map(|step| (start + step) % n)
            .filter(|i| matches(*i));
        let first = found.next()?;
        Some(if found.next().is_some() {
            Match::Highlight(first)
        } else {
            Match::Choose(first)
        })
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Match {
    Highlight(usize),
    Choose(usize),
}

pub struct TrayMenu {
    items: Items,
    focus: FocusHandle,
    highlight: Option<usize>,
    scroll: ScrollHandle,
    marked: Vec<u16>,
    ended: bool,
}
impl EventEmitter<Choice> for TrayMenu {}
impl Focusable for TrayMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl TrayMenu {
    pub fn new(items: Items, keyboard: bool, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        Self {
            items,
            focus,
            highlight: keyboard.then_some(0),
            scroll: ScrollHandle::new(),
            marked: Vec::new(),
            ended: false,
        }
    }
    pub fn preferred_width(&self, w: &Window, cx: &App) -> i32 {
        self.items.width(w, cx)
    }
    pub fn finish(&mut self, choice: Choice, cx: &mut Context<Self>) {
        if !self.ended {
            self.ended = true;
            cx.emit(choice);
        }
    }
    fn select(&mut self, index: usize, keyboard: bool, cx: &mut Context<Self>) {
        if self.highlight != Some(index) {
            self.highlight = Some(index);
            if keyboard {
                self.scroll.scroll_to_item(index);
            }
            cx.notify();
        }
    }
    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        self.finish(self.items.0[index].action, cx);
    }
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let m = stroke.modifiers;
        if self.ended || m.platform || m.alt || m.control || !self.marked.is_empty() {
            return;
        }
        let count = self.items.0.len();
        let selected = self.highlight;
        let next = match stroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                self.finish(Choice::Cancel, cx);
                return;
            }
            "home" => Match::Highlight(0),
            "end" => Match::Highlight(count - 1),
            "down" => Match::Highlight(selected.map_or(0, |i| (i + 1) % count)),
            "up" => Match::Highlight(selected.map_or(count - 1, |i| (i + count - 1) % count)),
            _ if event.is_held => return,
            "enter" | "space" => {
                if let Some(i) = selected {
                    Match::Choose(i)
                } else {
                    return;
                }
            }
            _ => {
                let text = stroke.key_char.as_deref().unwrap_or(&stroke.key);
                let mut chars = text.chars();
                let Some(ch) = chars.next() else { return };
                if chars.next().is_some() || !ch.is_ascii() {
                    return;
                }
                let Some(next) = self.items.mnemonic(ch, selected) else {
                    return;
                };
                next
            }
        };
        cx.stop_propagation();
        match next {
            Match::Choose(i) => self.choose(i, cx),
            Match::Highlight(i) => self.select(i, true, cx),
        }
    }
}

impl Render for TrayMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let target = cx.entity();
        let focus = self.focus.clone();
        let name = cx
            .global::<Appearance>()
            .language()
            .text("Lexift Next 菜单", "Lexift Next menu");
        v_flex()
            .id("tray-menu")
            .test_support()
            .role(Role::Menu)
            .accessibility_id("tray-menu")
            .aria_label(name)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .relative()
            .child(
                gpui_kit::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus,
                            gpui_kit::ElementInputHandler::new(bounds, target),
                            cx,
                        );
                    },
                )
                .absolute()
                .inset_0(),
            )
            .size_full()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .text_color(theme.foreground)
            .p(px((INSET - 1) as f32))
            .text_sm()
            .child(
                v_flex()
                    .id("tray-rows")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(self.items.0.iter().enumerate().map(|(index, row)| {
                        let active = self.highlight == Some(index);
                        let color = if row.action == Choice::Run(QUIT) {
                            theme.danger
                        } else if active {
                            theme.primary
                        } else {
                            theme.muted_foreground
                        };
                        let id = row.id.clone();
                        let command = ListItem::new(id.clone())
                            .accessibility_id(id.clone())
                            .role(Role::MenuItem)
                            .accessibility_label(match &row.shortcut {
                                Some(key) => SharedString::from(format!("{}  {key}", row.title)),
                                None => row.title.into(),
                            })
                            .selected(active)
                            .when(active, |item| item.aria_active_descendant())
                            .aria_selected(active)
                            .h(px(ROW as f32))
                            .w_full()
                            .flex_none()
                            .rounded_md()
                            .on_mouse_enter(
                                cx.listener(move |this, _, _, cx| this.select(index, false, cx)),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(index, cx)))
                            .child(
                                h_flex()
                                    .w_full()
                                    .px_1()
                                    .gap_2p5()
                                    .child(
                                        Icon::default()
                                            .path(format!("icons/{}.svg", row.icon))
                                            .size_4()
                                            .text_color(color),
                                    )
                                    .child(div().min_w_0().flex_1().truncate().child(row.title))
                                    .when_some(row.shortcut.as_ref(), |item, shortcut| {
                                        item.child(
                                            div()
                                                .id("binding")
                                                .role(Role::Label)
                                                .accessibility_id(format!("{id}-binding"))
                                                .aria_value(shortcut.clone())
                                                .flex_none()
                                                .child(
                                                    Kbd::label(shortcut.clone())
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground),
                                                ),
                                        )
                                    }),
                            );
                        v_flex()
                            .flex_none()
                            .w_full()
                            .when(row.divider, |cell| {
                                cell.child(
                                    div().flex_none().mx_2().my_1().h(px(1.)).bg(theme.border),
                                )
                            })
                            .child(command)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext, TestAppContext, base::Root, size, test::TestWindowExt};
    use lexift_commands::{Catalog, OPEN_GUIDE, OPEN_SETTINGS};
    use std::{cell::RefCell, rc::Rc};

    fn items(lang: Language) -> Items {
        let catalog = Catalog::builtins();
        let mut items = Items::new(lang, Some(Hotkey::default()));
        for id in [OPEN_SETTINGS, OPEN_GUIDE, QUIT] {
            items.push(lang, catalog.get(id).unwrap(), None, id == QUIT);
        }
        items
    }
    #[test]
    fn repeated_initials_cycle_and_a_unique_label_runs() {
        for (lang, open, quit) in [
            (Language::English, 'o', 'Q'),
            (Language::SimplifiedChinese, '打', '退'),
        ] {
            let item = items(lang);
            assert_eq!(item.height(), 159);
            assert_eq!(item.mnemonic(open, None), Some(Match::Highlight(0)));
            assert_eq!(item.mnemonic(open, Some(0)), Some(Match::Highlight(1)));
            assert_eq!(item.mnemonic(open, Some(1)), Some(Match::Highlight(2)));
            assert_eq!(item.mnemonic(open, Some(2)), Some(Match::Highlight(0)));
            assert_eq!(item.mnemonic(quit, Some(2)), Some(Match::Choose(3)));
            assert_eq!(item.mnemonic('?', Some(2)), None);
        }
    }
    #[gpui_kit::test]
    fn keys_wrap_skip_separators_and_dispatch_exactly_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx);
        });
        for (keys, want) in [
            (&["up", "space", "escape"][..], Choice::Run(QUIT)),
            (&["down", "end", "home", "enter", "escape"], Choice::Panel),
            (&["o", "o", "enter", "space"], Choice::Run(OPEN_SETTINGS)),
            (&["end", "down", "escape", "enter"], Choice::Cancel),
            (&["q", "escape"], Choice::Run(QUIT)),
        ] {
            let list = items(Language::English);
            let seen = Rc::new(RefCell::new(Vec::new()));
            let record = seen.clone();
            let window = cx.open_window(size(px(320.), px(list.height() as f32)), |w, cx| {
                let view = cx.new(|cx| TrayMenu::new(list, false, w, cx));
                App::subscribe(cx, &view, move |_, e: &Choice, _| {
                    record.borrow_mut().push(*e)
                })
                .detach();
                w.activate_window();
                Root::new(view, w, cx)
            });
            cx.run_until_parked();
            cx.update_window(window.into(), |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(w.find("tray-menu").role(), Some(Role::Menu));
                let last = w.find("tray-app.quit");
                assert_eq!(last.role(), Some(Role::MenuItem));
                assert!(last.bounds().bottom() <= w.viewport_size().height);
                for k in keys {
                    w.press(k, cx);
                }
            })
            .unwrap();
            assert_eq!(&*seen.borrow(), &[want]);
            cx.update_window(window.into(), |_, w, _| w.remove_window())
                .unwrap();
        }
    }
}
