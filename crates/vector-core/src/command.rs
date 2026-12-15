use crate::document::Document;

/// Snapshot-based Undo/Redo history for reliable Phase 1 editing.
#[derive(Debug, Clone)]
pub struct History {
    undo_stack: Vec<(String, Document)>,
    redo_stack: Vec<(String, Document)>,
    max_entries: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_entries: 100,
        }
    }
}

impl History {
    pub fn push_snapshot(&mut self, label: impl Into<String>, prev_doc: Document) {
        self.redo_stack.clear();
        self.undo_stack.push((label.into(), prev_doc));
        if self.undo_stack.len() > self.max_entries {
            self.undo_stack.remove(0);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|(l, _)| l.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|(l, _)| l.as_str())
    }

    pub fn undo(&mut self, current: &mut Document) -> bool {
        if let Some((label, prev)) = self.undo_stack.pop() {
            let current_clone = current.clone();
            self.redo_stack.push((label, current_clone));
            *current = prev;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self, current: &mut Document) -> bool {
        if let Some((label, next)) = self.redo_stack.pop() {
            let current_clone = current.clone();
            self.undo_stack.push((label, current_clone));
            *current = next;
            true
        } else {
            false
        }
    }

    /// Returns undo entry labels from oldest (index 0) to most recent.
    pub fn undo_labels(&self) -> Vec<&str> {
        self.undo_stack.iter().map(|(l, _)| l.as_str()).collect()
    }

    /// Returns redo entry labels from next-to-redo (index 0) to furthest future state.
    pub fn redo_labels(&self) -> Vec<&str> {
        self.redo_stack.iter().rev().map(|(l, _)| l.as_str()).collect()
    }

    /// Undoes `steps` times (e.g. clicking an earlier entry in the History docker).
    pub fn undo_steps(&mut self, steps: usize, current: &mut Document) -> usize {
        let mut done = 0;
        for _ in 0..steps {
            if self.undo(current) {
                done += 1;
            } else {
                break;
            }
        }
        done
    }

    /// Redoes `steps` times (e.g. clicking a future entry in the History docker).
    pub fn redo_steps(&mut self, steps: usize, current: &mut Document) -> usize {
        let mut done = 0;
        for _ in 0..steps {
            if self.redo(current) {
                done += 1;
            } else {
                break;
            }
        }
        done
    }
}
