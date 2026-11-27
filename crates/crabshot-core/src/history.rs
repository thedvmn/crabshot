use std::sync::Arc;

use crate::document::Document;

/// Snapshot-based undo/redo over [`Document`].
///
/// Each committed edit stores a whole document; documents are small (a selection and a
/// handful of shapes), and snapshots cannot drift out of sync the way inverse commands can.
#[derive(Clone, Debug)]
pub struct History {
    states: Vec<Arc<Document>>,
    cursor: usize,
    limit: usize,
}

impl History {
    pub const DEFAULT_LIMIT: usize = 200;

    pub fn new(initial: Document) -> Self {
        Self::with_limit(initial, Self::DEFAULT_LIMIT)
    }

    pub fn with_limit(initial: Document, limit: usize) -> Self {
        Self {
            states: vec![Arc::new(initial)],
            cursor: 0,
            limit: limit.max(1),
        }
    }

    pub fn current(&self) -> &Arc<Document> {
        &self.states[self.cursor]
    }

    /// Records `document` as the new current state, discarding any redo states.
    /// Returns false (and records nothing) if it equals the current state.
    pub fn commit(&mut self, document: Document) -> bool {
        if **self.current() == document {
            return false;
        }
        self.states.truncate(self.cursor + 1);
        self.states.push(Arc::new(document));
        if self.states.len() > self.limit {
            let excess = self.states.len() - self.limit;
            self.states.drain(..excess);
        }
        self.cursor = self.states.len() - 1;
        true
    }

    /// Applies `edit` to a copy of the current document and commits the result.
    pub fn edit(&mut self, edit: impl FnOnce(&mut Document)) -> bool {
        let mut document = (**self.current()).clone();
        edit(&mut document);
        self.commit(document)
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.states.len()
    }

    pub fn undo(&mut self) -> bool {
        let can = self.can_undo();
        if can {
            self.cursor -= 1;
        }
        can
    }

    pub fn redo(&mut self) -> bool {
        let can = self.can_redo();
        if can {
            self.cursor += 1;
        }
        can
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Color, ShapeKind, StepShape, StepStyle},
        geometry::{Point, Rect},
    };

    fn step(x: f32) -> ShapeKind {
        ShapeKind::Step {
            center: Point::new(x, 10.0),
            style: StepStyle {
                diameter: 24.0,
                fill: Color::rgb(0xef4444),
                text: Color::rgb(0xffffff),
                shape: StepShape::Circle,
            },
        }
    }

    fn history() -> History {
        let mut d = Document::new();
        d.set_selection(Some(Rect::new(0.0, 0.0, 100.0, 100.0)));
        History::new(d)
    }

    #[test]
    fn undo_redo_walk_the_snapshots() {
        let mut h = history();
        h.edit(|d| {
            d.add(step(10.0));
        });
        h.edit(|d| {
            d.add(step(20.0));
        });
        assert_eq!(h.current().next_step_number(), 3);
        assert!(h.undo());
        assert_eq!(h.current().next_step_number(), 2);
        assert!(h.undo());
        assert!(!h.undo());
        assert!(h.redo() && h.redo());
        assert!(!h.redo());
        assert_eq!(h.current().next_step_number(), 3);
    }

    #[test]
    fn committing_after_undo_drops_redo_states() {
        let mut h = history();
        h.edit(|d| {
            d.add(step(10.0));
        });
        h.undo();
        h.edit(|d| d.set_selection(Some(Rect::new(0.0, 0.0, 50.0, 50.0))));
        assert!(!h.can_redo());
        assert_eq!(h.current().shapes().len(), 0);
    }

    #[test]
    fn undoing_a_step_makes_its_number_next_again() {
        let mut h = history();
        for x in [10.0, 20.0, 30.0] {
            h.edit(|d| {
                d.add(step(x));
            });
        }
        h.undo();
        assert_eq!(h.current().next_step_number(), 3);
    }

    #[test]
    fn no_op_edits_are_not_recorded() {
        let mut h = history();
        assert!(!h.edit(|_| {}));
        assert!(!h.can_undo());
    }

    #[test]
    fn limit_discards_the_oldest_states() {
        let mut h = History::with_limit(Document::new(), 3);
        for x in [1.0, 2.0, 3.0, 4.0] {
            h.edit(|d| {
                d.add(step(x));
            });
        }
        assert!(h.undo() && h.undo());
        assert!(!h.undo());
        assert_eq!(h.current().shapes().len(), 2);
    }
}
