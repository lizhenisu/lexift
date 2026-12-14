use crate::{Layer, Rect, WindowCandidate};
use lexift_capture::{WindowToken, layers, window_candidate};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Layout {
    pub windows: Vec<WindowCandidate>,
    pub layers: Vec<Layer>,
    pub threads: HashMap<WindowToken, u32>,
}

impl Layout {
    pub fn push(
        &mut self,
        candidate: WindowCandidate,
        tid: u32,
        coverage: Vec<Rect>,
        target: bool,
        opaque: bool,
    ) {
        if target {
            self.windows.push(candidate);
        }
        self.threads.insert(candidate.window, tid);
        self.layers.push(Layer {
            candidate,
            coverage,
            selectable: target && opaque,
        });
    }

    pub fn stable(mut self, after: Self) -> (Self, bool) {
        let same_thread = |k: &WindowToken| self.threads.get(k) == after.threads.get(k);
        let stable = layers::stable(&self.layers, &after.layers)
            && self
                .layers
                .iter()
                .filter(|l| l.selectable)
                .all(|l| same_thread(&l.candidate.window));
        self.windows = window_candidate::stable(&self.windows, &after.windows);
        self.windows.retain(|w| same_thread(&w.window));
        self.threads
            .retain(|k, tid| after.threads.get(k) == Some(tid));
        (self, stable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout(thread: u32, x: i32, overlay: bool) -> Layout {
        let mut stack = Layout::default();
        for (rank, token) in [7, 8].into_iter().enumerate() {
            let bounds = Rect::new(if rank == 0 { x } else { 0 }, 2, 90, 91);
            let candidate = WindowCandidate {
                window: WindowToken(token),
                process_id: 17,
                bounds,
                order: rank as u32,
            };
            stack.push(
                candidate,
                if rank == 0 { thread } else { 52 },
                vec![bounds],
                rank != 0 || !overlay,
                rank != 0 || !overlay,
            );
        }
        stack
    }

    #[test]
    fn keep_stable_single_hits_but_disable_changed_visibility_stacks() {
        let a = || layout(46, 0, false);
        for b in [
            layout(47, 0, false),
            layout(46, -5, false),
            layout(46, 0, true),
        ] {
            let (stack, usable) = a().stable(b);
            assert!(!usable);
            assert_eq!(stack.windows.len(), 1);
            assert_eq!(stack.windows[0].window, WindowToken(8));
        }
        let (stack, usable) = a().stable(a());
        assert!(usable && stack.windows.len() == 2);
    }

    #[test]
    fn an_unselectable_foreground_shape_still_occludes() {
        let a = layout(7, 0, true);
        let b = layout(7, 0, true);
        let (stack, stable) = a.stable(b);
        assert!(stable);
        assert!(!stack.layers[0].selectable && stack.layers[1].selectable);
        assert_eq!(stack.windows.len(), 1);
    }
}
