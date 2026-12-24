use super::Mask;
use std::{collections::HashSet, marker::PhantomData};

/// Track retained vector allocations for one pass over live selections.
/// Keep the masks borrowed until the last charge so that a freed address
/// cannot be recycled by another selection in this pass.
#[derive(Default)]
pub struct MaskStorage<'a> {
    seen: HashSet<*const ()>,
    owners: PhantomData<&'a Mask>,
}

impl<'a> MaskStorage<'a> {
    /// Additional capacity retained by this mask, excluding shared buffers.
    pub fn charge(&mut self, mask: &'a Mask) -> usize {
        mask.buffer_bytes(Some(&mut self.seen))
    }
}

pub(crate) struct Buffers<'s> {
    bytes: usize,
    seen: Option<&'s mut HashSet<*const ()>>,
}

impl Buffers<'_> {
    pub(crate) fn add<T>(&mut self, data: &Vec<T>) {
        let bytes = data.capacity() * size_of::<T>();
        if bytes != 0
            && self
                .seen
                .as_deref_mut()
                .is_none_or(|seen| seen.insert(data.as_ptr().cast()))
        {
            self.bytes = self.bytes.saturating_add(bytes);
        }
    }
}

impl Mask {
    /// Standalone capacity for document limits. No collection or hashing.
    pub fn owned_bytes(&self) -> usize {
        self.buffer_bytes(None)
    }
    fn buffer_bytes(&self, seen: Option<&mut HashSet<*const ()>>) -> usize {
        let mut buffers = Buffers { bytes: 0, seen };
        buffers.add(&self.parts);
        buffers.add(&self.edges);
        if let Some(coverage) = &self.coverage {
            buffers.add(&coverage.parts);
            buffers.add(&coverage.edges);
        }
        if let Some(outline) = &self.outline {
            outline.account(&mut buffers);
        }
        buffers.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Point, Rect, polygon};
    fn curve() -> Mask {
        polygon::coverage(
            &[
                Point { x: 2, y: 2 },
                Point { x: 90, y: 11 },
                Point { x: 23, y: 86 },
            ],
            &[Rect::new(0, 0, 150, 150)],
            9,
        )
        .unwrap()
    }
    #[test]
    fn cloned_mask_keeps_private_sample_edges_but_shares_render_coverage() {
        let original = curve();
        let copy = original.clone();
        let fresh = curve();
        assert!(!copy.edges.is_empty());
        let mut ledger = MaskStorage::default();
        assert_eq!(ledger.charge(&original), original.owned_bytes());
        assert_eq!(
            ledger.charge(&copy),
            copy.edges.capacity() * size_of::<crate::mask::Span>()
        );
        assert_eq!(ledger.charge(&copy), 0);
        assert_eq!(ledger.charge(&fresh), fresh.owned_bytes());
    }
    #[test]
    fn translated_curve_reuses_vertices_but_owns_its_new_pixel_coordinates() {
        let original = curve();
        let moved = original.translated(Point { x: 4, y: 9 });
        let mut ledger = MaskStorage::default();
        ledger.charge(&original);
        let charged = ledger.charge(&moved);
        assert!(charged >= moved.parts.capacity() * size_of::<Rect>());
        assert!(charged < moved.owned_bytes());
        let mut reverse = MaskStorage::default();
        assert_eq!(
            reverse.charge(&moved) + reverse.charge(&original),
            original.owned_bytes() + charged
        );
    }
}
