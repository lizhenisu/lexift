use super::*;

fn rows(count: u64) -> Vec<PinRow> {
    (1..=count)
        .map(|id| PinRow::text(id, "sample".into(), false, true))
        .collect()
}

struct List {
    window: AnyWindowHandle,
    view: Entity<PinManager>,
}

impl List {
    fn new(count: u64, cx: &mut TestAppContext) -> Self {
        let height = px(PinManager::preferred_height(count as usize) as f32);
        let mut view = None;
        let window = cx.open_window(size(px(448.), height), |w, cx| {
            let manager = cx.new(|cx| PinManager::new(rows(count), cx));
            manager.focus_handle(cx).focus(w, cx);
            w.activate_window();
            view = Some(manager.clone());
            Root::new(manager, w, cx)
        });
        cx.run_until_parked();
        Self {
            window: window.into(),
            view: view.unwrap(),
        }
    }

    fn press(&self, key: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, w, cx| {
            w.render_frame(cx);
            w.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn assert_page(&self, first: u64, count: u64, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, w, cx| {
            w.render_frame(cx);
            // Header (48) and list padding (8) start inside the outer border.
            for slot in 0..count {
                let id = first + slot;
                let row = w.find(format!("picture-row-{id}")).bounds();
                assert_eq!(row.top(), px(57. + 66. * slot as f32), "row {id}");
                assert_eq!(row.size.height, px(62.));
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn fitted_manager_does_not_scroll_when_selecting_the_last_row(cx: &mut TestAppContext) {
    init(cx);
    for count in [1, 2, 7] {
        let list = List::new(count, cx);
        list.assert_page(1, count, cx);
        list.press("end", cx);
        list.assert_page(1, count, cx);
        list.press("home", cx);
        list.assert_page(1, count, cx);
    }
}

#[gpui_kit::test]
fn manager_last_page_and_removal_keep_the_same_vertical_padding(cx: &mut TestAppContext) {
    init(cx);
    let list = List::new(21, cx);
    list.assert_page(1, 7, cx);
    list.press("end", cx);
    list.assert_page(15, 7, cx);
    list.press("up", cx);
    list.assert_page(15, 7, cx);
    cx.update(|cx| {
        list.view
            .update(cx, |view, cx| view.update_rows(rows(7), cx))
    });
    cx.run_until_parked();
    list.assert_page(1, 7, cx);
    list.press("end", cx);
    list.assert_page(1, 7, cx);
}
