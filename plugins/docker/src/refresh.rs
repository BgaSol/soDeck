use crate::browser::Work;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

// A refresh owns reads, never the user's mutation or collaboration receipt.
#[derive(Default)]
pub struct RefreshState {
    pub generation: u64,
    pub engine_pending: bool,
    pub engine_started: bool,
    pub manual: bool,
    pending: BTreeMap<String, u64>,
    pub error: Option<String>,
    pub observed_at: u64,
    deadline: Option<Instant>,
}
impl RefreshState {
    pub fn active(&self) -> bool {
        self.engine_pending || !self.pending.is_empty()
    }
    pub fn start(&mut self, manual: bool) -> bool {
        if self.active() {
            self.manual |= manual;
            if self.engine_started {
                return false;
            }
            self.engine_pending = true;
            self.engine_started = true;
            return true;
        }
        self.generation += 1;
        self.engine_pending = true;
        self.engine_started = true;
        self.manual = manual;
        self.error = None;
        self.deadline = Some(Instant::now() + Duration::from_secs(120));
        true
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
    pub fn track(&mut self, work: &Work) {
        if !self.active() {
            self.manual = false;
            self.error = None;
            self.engine_started = false;
            self.deadline = Some(Instant::now() + Duration::from_secs(120));
        }
        let (key, generation) = work_key(work);
        self.pending.insert(key, generation);
    }
    pub fn finish(&mut self, work: &Work, error: Option<String>) {
        let (key, generation) = work_key(work);
        if self.pending.get(&key) == Some(&generation) {
            self.pending.remove(&key);
            if error.is_some() {
                self.error = error;
            }
        }
    }
    pub fn engine_finished(&mut self, error: Option<String>) {
        self.engine_pending = false;
        if error.is_some() {
            self.error = error;
        }
    }
    pub fn settle(&mut self, now: u64) {
        if !self.active() && self.deadline.is_some() {
            if self.error.is_none() {
                self.observed_at = now;
            }
            self.deadline = None;
        }
    }
    pub fn cancel(&mut self) {
        self.generation += 1;
        self.engine_pending = false;
        self.pending.clear();
        self.engine_started = false;
        self.deadline = None;
        self.manual = false;
    }
    pub fn snapshot(&self) -> Value {
        json!({"active":self.active(),"manual":self.manual,"error":self.error,"observedAt":self.observed_at})
    }
}
fn work_key(work: &Work) -> (String, u64) {
    match work {
        Work::Index {
            kind, generation, ..
        } => (kind.name().into(), *generation),
        Work::Object {
            resource,
            generation,
            ..
        } => (resource.key(), *generation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::Kind;
    #[test]
    fn manual_refresh_joins_reads_and_finishes_only_after_all_targets() {
        let mut state = RefreshState::default();
        assert!(state.start(false));
        let work = Work::Index {
            kind: Kind::Container,
            generation: 1,
            ids: None,
            offset: 0,
        };
        state.track(&work);
        state.engine_finished(None);
        assert!(!state.start(true));
        assert!(state.manual && state.active());
        state.settle(10);
        assert_eq!(state.observed_at, 0);
        state.finish(&work, None);
        state.settle(20);
        assert!(!state.active());
        assert_eq!(state.observed_at, 20);
    }
    #[test]
    fn obsolete_completion_cannot_finish_a_newer_read_or_clear_its_error() {
        let mut state = RefreshState::default();
        state.start(true);
        let old = Work::Index {
            kind: Kind::Container,
            generation: 1,
            ids: None,
            offset: 0,
        };
        let new = Work::Index {
            kind: Kind::Container,
            generation: 2,
            ids: None,
            offset: 0,
        };
        state.track(&old);
        state.track(&new);
        state.engine_finished(None);
        state.finish(&old, None);
        assert!(state.active());
        state.finish(&new, Some("offline".into()));
        state.settle(20);
        assert_eq!(state.observed_at, 0);
        assert_eq!(state.error.as_deref(), Some("offline"));
    }
    #[test]
    fn retrying_a_failed_standalone_read_clears_its_previous_error() {
        let mut state = RefreshState::default();
        let old = Work::Index {
            kind: Kind::Container,
            generation: 1,
            ids: None,
            offset: 0,
        };
        state.track(&old);
        state.finish(&old, Some("offline".into()));
        state.settle(10);
        let next = Work::Index {
            kind: Kind::Container,
            generation: 2,
            ids: None,
            offset: 0,
        };
        state.track(&next);
        assert!(state.error.is_none());
        state.finish(&next, None);
        state.settle(20);
        assert_eq!(state.observed_at, 20);
    }
    #[test]
    fn manual_refresh_adds_engine_read_to_a_standalone_read_only_once() {
        let mut state = RefreshState::default();
        let work = Work::Index {
            kind: Kind::Container,
            generation: 1,
            ids: None,
            offset: 0,
        };
        state.track(&work);
        assert!(state.start(true));
        assert!(state.engine_pending);
        state.engine_finished(None);
        assert!(!state.start(true));
        state.finish(&work, None);
        assert!(!state.active());
    }
    #[test]
    fn cancelled_reads_cannot_advance_the_successful_collection_time() {
        let mut state = RefreshState::default();
        state.start(false);
        state.engine_finished(None);
        state.settle(10);
        state.start(false);
        state.cancel();
        state.settle(20);
        assert_eq!(state.observed_at, 10);
    }
}
