//! A virtualized list: only the rows on screen are built, so lists of tens of thousands of
//! local charts stay instant to draw and scroll.

use iced::widget::{column, container, scrollable, space};
use iced::{Element, Length, Task};

pub const ROW_H: f32 = 34.0;

#[derive(Debug, Default, Clone, Copy)]
pub struct VList {
    offset: f32,
    height: f32,
    /// Lets the list be scrolled back to the top after its contents change.
    id: Option<&'static str>,
    pending_top: bool,
    /// Height of a row (0: `ROW_H`).
    row_h: f32,
}

impl VList {
    pub fn on_scroll(&mut self, vp: scrollable::Viewport) {
        self.offset = vp.absolute_offset().y;
        self.height = vp.bounds().height;
    }

    pub fn set_up(&mut self, id: &'static str, row_h: f32) {
        self.id = Some(id);
        self.row_h = row_h;
    }

    /// The contents changed: scroll back to the top (see `take_scroll_task`).
    pub fn reset(&mut self) {
        self.offset = 0.0;
        self.pending_top = true;
    }

    /// Task that scrolls the list to the top if `reset` was called since the last call.
    pub fn take_scroll_task<T: Send + 'static>(&mut self) -> Task<T> {
        match (std::mem::take(&mut self.pending_top), self.id) {
            (true, Some(id)) => iced::widget::operation::snap_to(id, scrollable::RelativeOffset::START),
            _ => Task::none(),
        }
    }

    fn row_h(&self) -> f32 {
        if self.row_h > 0.0 { self.row_h } else { ROW_H }
    }

    /// Rows `first..last` to build for a list of `len` rows.
    fn window(&self, len: usize) -> (usize, usize) {
        let height = if self.height > 0.0 { self.height } else { 1200.0 };
        let first = ((self.offset / self.row_h()) as usize).saturating_sub(2).min(len);
        let last = (first + (height / self.row_h()) as usize + 5).min(len);
        (first, last)
    }

    pub fn view<'a, M: 'a>(
        &self,
        len: usize,
        row: impl Fn(usize) -> Element<'a, M>,
        on_scroll: impl Fn(scrollable::Viewport) -> M + 'a,
    ) -> Element<'a, M> {
        let (first, last) = self.window(len);
        let h = self.row_h();
        let mut col = column![space().height(first as f32 * h)];
        for i in first..last {
            col = col.push(container(row(i)).height(h).width(Length::Fill));
        }
        col = col.push(space().height((len - last) as f32 * h));
        let mut s = scrollable(col.width(Length::Fill)).on_scroll(on_scroll).height(Length::Fill).width(Length::Fill);
        if let Some(id) = self.id {
            s = s.id(id);
        }
        s.into()
    }
}
