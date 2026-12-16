//! Keep the common outputs one click away. Source-dependent actions are
//! resolved when the overflow opens and revalidated before dispatch.
use super::*;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

#[derive(Clone, Copy)]
enum Choice {
    Perform(Action),
    Cursor,
    Ratio,
}

pub(super) fn menu(
    mut menu: PopupMenu,
    owner: WeakEntity<Board>,
    index: usize,
    focus: FocusHandle,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(board) = owner.upgrade() else {
        return menu;
    };
    let b = board.read(cx);
    let Some(bounds) = b.selection.confirmed() else {
        return menu;
    };
    let lang = cx.global::<Appearance>().language();
    let live = !b.historical;
    let ready = b.active() && !b.selection.busy() && !b.confirm_reset;
    let rect = b.selection.mode() == Mode::Rectangle;
    let locked = b.selection.editor().aspect().is_some();
    let pointer = b.cursor_visible;
    let show_cursor = b.cursor.is_some();
    let entry = |name: &'static str, symbol: IconName, choice: Choice, checked: bool| {
        let weak = owner.clone();
        let focus = focus.clone();
        PopupMenuItem::new(name)
            .icon(Icon::default().path(symbol.path()))
            .checked(checked)
            .disabled(!ready)
            .on_click(move |_, w, cx| {
                let _ = weak.update(cx, |b, cx| {
                    if !b.active()
                        || b.host != index
                        || b.selection.busy()
                        || b.selection.confirmed() != Some(bounds)
                        || b.confirm_reset
                        || b.canvas.read(cx).text_editing()
                    {
                        return;
                    }
                    focus.focus(w, cx);
                    match choice {
                        Choice::Perform(action) => b.request(action, cx),
                        Choice::Cursor => b.toggle_cursor(cx),
                        Choice::Ratio => b.change_lock(cx),
                    }
                });
            })
    };
    if live {
        menu = menu
            .item(entry(
                lang.text("长截图", "Scrolling screenshot"),
                IconName::ScreenShare,
                Choice::Perform(Action::Scroll),
                false,
            ))
            .item(entry(
                lang.text("录制选区", "Record selection"),
                IconName::Video,
                Choice::Perform(Action::Record),
                false,
            ))
            .item(entry(
                lang.text("实时贴图", "Live pin"),
                IconName::Pin,
                Choice::Perform(Action::LivePin),
                false,
            ))
            .separator();
    }
    if rect {
        menu = menu
            .item(entry(
                lang.text("保存区域…", "Save region…"),
                IconName::BookmarkPlus,
                Choice::Perform(Action::SaveRegion),
                false,
            ))
            .item(entry(
                lang.text("位置和尺寸…", "Position and size…"),
                IconName::Scaling,
                Choice::Perform(Action::Size),
                false,
            ))
            .item(entry(
                lang.text("锁定比例", "Lock aspect ratio"),
                if locked {
                    IconName::Lock
                } else {
                    IconName::LockOpen
                },
                Choice::Ratio,
                locked,
            ));
    }
    if show_cursor {
        menu = menu.item(entry(
            lang.text("包含鼠标指针", "Include pointer"),
            IconName::MousePointer2,
            Choice::Cursor,
            pointer,
        ));
    }
    if live {
        menu = menu.item(entry(
            lang.text("刷新画面", "Refresh screen"),
            IconName::RefreshCw,
            Choice::Perform(Action::Refresh),
            false,
        ));
    }
    if rect || show_cursor || live {
        menu = menu.separator();
    }
    menu.item(entry(
        lang.text("快速保存", "Quick save"),
        IconName::Save,
        Choice::Perform(Action::QuickSave),
        false,
    ))
    .item(entry(
        lang.text("更改快速保存位置…", "Change quick save folder…"),
        IconName::FolderOpen,
        Choice::Perform(Action::Directory),
        false,
    ))
}
