//! Keyed worker jobs with stale-result cancellation for views and plugins.
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

struct JobSlot<K, M> {
    active: Option<(K, Receiver<M>)>,
    generation: Arc<AtomicU64>,
    cancelled_key: Option<K>,
}

impl<K, M> Default for JobSlot<K, M> {
    fn default() -> Self {
        Self {
            active: None,
            generation: Arc::new(AtomicU64::new(0)),
            cancelled_key: None,
        }
    }
}

impl<K: Send + Clone + 'static, M: Send + 'static> JobSlot<K, M> {
    fn start(
        &mut self,
        key: K,
        worker: impl FnOnce(&(dyn Fn() -> bool + Sync), &(dyn Fn(M) -> bool + Sync)) -> M
            + Send
            + 'static,
    ) {
        self.cancel();
        self.cancelled_key = None;
        let generation = Arc::clone(&self.generation);
        let expected = generation.load(Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let cancelled = || generation.load(Ordering::Relaxed) != expected;
            let publish_generation = Arc::clone(&generation);
            let publish_sender = sender.clone();
            let publish = move |event: M| {
                publish_generation.load(Ordering::Relaxed) == expected
                    && publish_sender.send(event).is_ok()
            };
            let final_event = worker(&cancelled, &publish);
            if !cancelled() {
                let _ = sender.send(final_event);
            }
        });
        self.active = Some((key, receiver));
    }

    fn cancel(&mut self) -> bool {
        let was_active = self.active.is_some();
        if let Some((key, _)) = &self.active {
            self.cancelled_key = Some(key.clone());
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.active = None;
        was_active
    }

    fn reset(&mut self) -> bool {
        let was_active = self.cancel();
        self.cancelled_key = None;
        was_active
    }

    fn is_cancelled_for(&self, key: &K) -> bool
    where
        K: PartialEq,
    {
        self.cancelled_key.as_ref() == Some(key)
    }

    fn is_busy(&self) -> bool {
        self.active.is_some()
    }

    fn key(&self) -> Option<&K> {
        self.active.as_ref().map(|(key, _)| key)
    }

    fn receive(&self, disconnected: &str) -> Option<Result<M, String>> {
        let (_, receiver) = self.active.as_ref()?;
        match receiver.try_recv() {
            Ok(event) => Some(Ok(event)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(disconnected.to_owned())),
        }
    }

    fn finish(&mut self) -> K {
        self.active.take().expect("An active job was just polled").0
    }
}

pub(super) struct BackgroundJob<K, T> {
    slot: JobSlot<K, Result<T, String>>,
}

pub(super) enum JobEvent<T, P> {
    Progress(P),
    Finished(Result<T, String>),
}

/// A keyed worker that can publish intermediate previews before its final result.
pub(super) struct ProgressJob<K, T, P> {
    slot: JobSlot<K, JobEvent<T, P>>,
}

impl<K, T, P> Default for ProgressJob<K, T, P> {
    fn default() -> Self {
        Self {
            slot: JobSlot::default(),
        }
    }
}

impl<K: Send + Clone + 'static, T: Send + 'static, P: Send + 'static> ProgressJob<K, T, P> {
    pub(super) fn start(
        &mut self,
        key: K,
        worker: impl FnOnce(&(dyn Fn() -> bool + Sync), &(dyn Fn(P) -> bool + Sync)) -> Result<T, String>
            + Send
            + 'static,
    ) {
        self.slot.start(key, move |cancelled, publish| {
            let progress = |value| publish(JobEvent::Progress(value));
            let result = worker(cancelled, &progress);
            JobEvent::Finished(result)
        });
    }

    pub(super) fn cancel(&mut self) -> bool {
        self.slot.cancel()
    }

    /// Cancel active work without suppressing a later retry with the same key.
    pub(super) fn reset(&mut self) -> bool {
        self.slot.reset()
    }

    /// True when the user cancelled work for this key and it should not auto-restart.
    pub(super) fn is_cancelled_for(&self, key: &K) -> bool
    where
        K: PartialEq,
    {
        self.slot.is_cancelled_for(key)
    }

    pub(super) fn is_busy(&self) -> bool {
        self.slot.is_busy()
    }

    pub(super) fn key(&self) -> Option<&K> {
        self.slot.key()
    }

    pub(super) fn poll(&mut self, disconnected: &str) -> Option<(K, JobEvent<T, P>)> {
        let event = self.slot.receive(disconnected)?;
        let key = self.slot.key()?.clone();
        match event {
            Ok(event @ JobEvent::Progress(_)) => Some((key, event)),
            Ok(event @ JobEvent::Finished(_)) => {
                let _ = self.slot.finish();
                Some((key, event))
            }
            Err(message) => {
                let _ = self.slot.finish();
                Some((key, JobEvent::Finished(Err(message))))
            }
        }
    }
}

impl<K, T> Default for BackgroundJob<K, T> {
    fn default() -> Self {
        Self {
            slot: JobSlot::default(),
        }
    }
}

impl<K: Send + Clone + 'static, T: Send + 'static> BackgroundJob<K, T> {
    pub(super) fn start(
        &mut self,
        key: K,
        worker: impl FnOnce(&(dyn Fn() -> bool + Sync)) -> Result<T, String> + Send + 'static,
    ) {
        self.slot
            .start(key, move |cancelled, _publish| worker(cancelled));
    }

    pub(super) fn cancel(&mut self) -> bool {
        self.slot.cancel()
    }

    /// Cancel active work without suppressing a later retry with the same key.
    pub(super) fn reset(&mut self) -> bool {
        self.slot.reset()
    }

    /// True when the user cancelled work for this key and it should not auto-restart.
    pub(super) fn is_cancelled_for(&self, key: &K) -> bool
    where
        K: PartialEq,
    {
        self.slot.is_cancelled_for(key)
    }

    pub(super) fn is_busy(&self) -> bool {
        self.slot.is_busy()
    }

    pub(super) fn key(&self) -> Option<&K> {
        self.slot.key()
    }

    pub(super) fn poll(&mut self, disconnected: &str) -> Option<(K, Result<T, String>)> {
        let event = self.slot.receive(disconnected)?;
        let key = self.slot.finish();
        let result = match event {
            Ok(result) => result,
            Err(message) => Err(message),
        };
        Some((key, result))
    }

    /// Poll a keyed result job and store its outcome in the view's cache.
    pub(super) fn finish_into(
        &mut self,
        cache: &mut Option<(K, Result<T, String>)>,
        disconnected: &str,
    ) -> Option<String>
    where
        K: Clone,
    {
        let (key, result) = self.poll(disconnected)?;
        let notice = result.as_ref().err().cloned();
        *cache = Some((key, result));
        notice
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_a_job_discards_its_stale_result() {
        let mut jobs = BackgroundJob::<usize, usize>::default();
        jobs.start(1, |_| Ok(10));
        jobs.start(2, |_| Ok(20));
        for _ in 0..1000 {
            if let Some((key, result)) = jobs.poll("worker stopped") {
                assert_eq!(key, 2);
                assert_eq!(result.unwrap(), 20);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("worker did not finish");
    }

    #[test]
    fn progress_is_published_before_the_keyed_result() {
        let mut jobs = ProgressJob::<usize, usize, usize>::default();
        jobs.start(7, |_, progress| {
            progress(3);
            Ok(5)
        });
        let mut saw_progress = false;
        for _ in 0..1000 {
            match jobs.poll("worker stopped") {
                Some((key, JobEvent::Progress(value))) => {
                    assert_eq!(key, 7);
                    assert_eq!(value, 3);
                    saw_progress = true;
                }
                Some((key, JobEvent::Finished(result))) => {
                    assert_eq!(key, 7);
                    assert_eq!(result.unwrap(), 5);
                    assert!(saw_progress);
                    return;
                }
                None => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
        panic!("worker did not finish");
    }

    #[test]
    fn cancellation_suppresses_auto_restart_for_the_same_key() {
        let mut jobs = BackgroundJob::<usize, usize>::default();
        jobs.start(1, |_| Ok(1));
        assert!(jobs.cancel());
        assert!(jobs.is_cancelled_for(&1));
        assert!(!jobs.is_cancelled_for(&2));
        jobs.start(1, |_| Ok(2));
        assert!(!jobs.is_cancelled_for(&1));
        jobs.cancel();
        assert!(jobs.is_cancelled_for(&1));
        jobs.reset();
        assert!(!jobs.is_cancelled_for(&1));
    }
}
