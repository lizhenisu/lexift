use crate::{Object, Session};
#[derive(Clone, Copy)]
pub(crate) struct Document<'a> {
    pub session: &'a Session,
    pub edit: Option<(Option<usize>, &'a Object)>,
}
impl<'a> From<&'a Session> for Document<'a> {
    fn from(session: &'a Session) -> Self {
        Self {
            session,
            edit: None,
        }
    }
}
impl<'a> Document<'a> {
    pub fn len(self) -> usize {
        self.session.objects.len()
            + usize::from(self.edit.is_some_and(|(index, _)| index.is_none()))
    }
    pub fn selected(self) -> Option<usize> {
        self.edit.map_or(self.session.selected, |(index, _)| {
            Some(index.unwrap_or(self.session.objects.len()))
        })
    }
    pub fn get(self, index: usize) -> Option<&'a Object> {
        if let Some((edited, object)) = self.edit
            && index == edited.unwrap_or(self.session.objects.len())
        {
            return Some(object);
        }
        self.session.objects.get(index)
    }
    pub fn objects(self) -> impl ExactSizeIterator<Item = &'a Object> {
        let len = self.len();
        (0..len).map(move |index| self.get(index).expect("document view index"))
    }
}
