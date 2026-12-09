//! One-at-a-time job slots with cooperative cancellation, shared by every
//! long-running desktop command (copy, compare, card scan, save jobs, scrape).

use rom_curator_core::native::Outcome;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

struct Active<Id> {
    id: Id,
    cancelled: Arc<AtomicBool>,
}

/// Holds at most one running job and its cancellation flag.
pub(crate) struct JobSlot<Id = u32> {
    active: Mutex<Option<Active<Id>>>,
    /// Shown when the slot's lock is poisoned, e.g. "Save backup is unavailable."
    unavailable: &'static str,
    /// Shown when a job already runs, e.g. "A save backup is already running."
    busy: &'static str,
}

/// A running job. Dropping it frees the slot, whatever the job's outcome.
pub(crate) struct Job<'a, Id> {
    slot: &'a JobSlot<Id>,
    cancelled: Arc<AtomicBool>,
}

impl<Id: PartialEq> JobSlot<Id> {
    pub(crate) const fn new(unavailable: &'static str, busy: &'static str) -> Self {
        Self { active: Mutex::new(None), unavailable, busy }
    }

    /// Starts job `id`, refusing while another job runs.
    pub(crate) fn start(&self, id: Id) -> Outcome<Job<'_, Id>> {
        let mut active = self.active.lock().map_err(|_| self.unavailable)?;
        if active.is_some() {
            return Err(self.busy.into());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        *active = Some(Active { id, cancelled: cancelled.clone() });
        Ok(Job { slot: self, cancelled })
    }

    /// Asks job `id` to stop. False when it is not the running job.
    pub(crate) fn cancel(&self, id: &Id) -> Outcome<bool> {
        let active = self.active.lock().map_err(|_| self.unavailable)?;
        let Some(job) = active.as_ref().filter(|job| job.id == *id) else {
            return Ok(false);
        };
        job.cancelled.store(true, Ordering::Relaxed);
        Ok(true)
    }

    /// Whether a job runs. An unusable slot counts as busy.
    pub(crate) fn is_active(&self) -> bool {
        self.active.lock().map_or(true, |active| active.is_some())
    }
}

impl<Id> Job<'_, Id> {
    /// The flag a worker polls; it may outlive this guard.
    pub(crate) fn cancelled(&self) -> Arc<AtomicBool> {
        self.cancelled.clone()
    }
}

impl<Id> Drop for Job<'_, Id> {
    fn drop(&mut self) {
        // A poisoned slot still frees, so one panic never blocks later jobs.
        let mut active = self.slot.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *active = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static SLOT: JobSlot = JobSlot::new("Unavailable.", "Already running.");

    #[test]
    fn one_job_at_a_time_and_cancel_targets_its_id() {
        let job = SLOT.start(1).unwrap();
        assert!(SLOT.is_active());
        assert_eq!(SLOT.start(2).err().as_deref(), Some("Already running."));
        assert!(!SLOT.cancel(&2).unwrap());
        assert!(SLOT.cancel(&1).unwrap());
        assert!(job.cancelled().load(Ordering::Relaxed));
        drop(job);
        assert!(!SLOT.is_active());
        assert!(!SLOT.cancel(&1).unwrap());
        drop(SLOT.start(2).unwrap());
    }
}
