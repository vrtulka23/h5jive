//! Keyed worker jobs with stale-result cancellation for views and plugins.
//!
//! Each slot runs at most one worker at a time and keeps only the newest
//! pending request. Rapidly changing inputs therefore coalesce instead of
//! accumulating threads and file descriptors that are still blocked in
//! uncancellable setup work.
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, Sender, TryRecvError},
    Arc, Mutex, PoisonError,
};

/// Captured generation used by workers to reject results after a view reset.
#[derive(Clone)]
pub(super) struct GenerationToken {
    generation: Arc<AtomicU64>,
    expected: u64,
}

impl GenerationToken {
    pub(super) fn capture(generation: &Arc<AtomicU64>) -> Self {
        Self {
            generation: Arc::clone(generation),
            expected: generation.load(Ordering::Relaxed),
        }
    }

    pub(super) fn is_stale(&self) -> bool {
        self.generation.load(Ordering::Relaxed) != self.expected
    }
}

type JobTask<M> =
    Box<dyn FnOnce(&(dyn Fn() -> bool + Sync), &(dyn Fn(M) -> bool + Sync)) + Send + 'static>;

struct PendingJob<M> {
    expected: u64,
    replacement: bool,
    sender: Sender<M>,
    task: JobTask<M>,
}

struct ExecutorState<M> {
    pending: Option<PendingJob<M>>,
    worker_alive: bool,
    shutdown: bool,
}

impl<M> Default for ExecutorState<M> {
    fn default() -> Self {
        Self {
            pending: None,
            worker_alive: false,
            shutdown: false,
        }
    }
}

struct JobSlot<K, M> {
    active: Option<(K, Receiver<M>)>,
    generation: Arc<AtomicU64>,
    cancelled_key: Option<K>,
    executor: Arc<Mutex<ExecutorState<M>>>,
}

impl<K, M> Default for JobSlot<K, M> {
    fn default() -> Self {
        Self {
            active: None,
            generation: Arc::new(AtomicU64::new(0)),
            cancelled_key: None,
            executor: Arc::new(Mutex::new(ExecutorState::default())),
        }
    }
}

impl<K, M> Drop for JobSlot<K, M> {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        let mut executor = self.executor.lock().unwrap_or_else(PoisonError::into_inner);
        executor.pending = None;
        executor.shutdown = true;
    }
}

fn run_jobs<M: Send + 'static>(executor: Arc<Mutex<ExecutorState<M>>>, generation: Arc<AtomicU64>) {
    loop {
        let pending = {
            let mut state = executor.lock().unwrap_or_else(PoisonError::into_inner);
            if state.shutdown {
                state.worker_alive = false;
                return;
            }
            let Some(pending) = state.pending.take() else {
                state.worker_alive = false;
                return;
            };
            pending
        };
        let PendingJob {
            expected,
            replacement: _,
            sender,
            task,
        } = pending;
        let cancelled = || generation.load(Ordering::Relaxed) != expected;
        let publish_generation = Arc::clone(&generation);
        let publish = move |event: M| {
            publish_generation.load(Ordering::Relaxed) == expected && sender.send(event).is_ok()
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            task(&cancelled, &publish);
        }));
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
        let replacement = self.active.is_some();
        self.cancel_inner(true);
        self.cancelled_key = None;
        let generation = Arc::clone(&self.generation);
        let expected = generation.load(Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        let publish_sender = sender.clone();
        let task: JobTask<M> = Box::new(move |cancelled, publish| {
            let final_event = worker(cancelled, publish);
            if !cancelled() {
                let _ = sender.send(final_event);
            }
        });
        let spawn = {
            let mut executor = self.executor.lock().unwrap_or_else(PoisonError::into_inner);
            executor.pending = Some(PendingJob {
                expected,
                replacement,
                sender: publish_sender,
                task,
            });
            if executor.worker_alive {
                false
            } else {
                executor.worker_alive = true;
                true
            }
        };
        self.active = Some((key, receiver));
        if spawn {
            let executor = Arc::clone(&self.executor);
            std::thread::Builder::new()
                .name("h5jive-job".into())
                .spawn(move || run_jobs(executor, generation))
                .expect("failed to spawn keyed background job");
        }
    }

    fn cancel(&mut self) -> bool {
        self.cancel_inner(false)
    }

    fn cancel_inner(&mut self, clear_pending: bool) -> bool {
        let was_active = self.active.is_some();
        if let Some((key, _)) = &self.active {
            self.cancelled_key = Some(key.clone());
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.active = None;
        let mut executor = self.executor.lock().unwrap_or_else(PoisonError::into_inner);
        if clear_pending || executor.pending.as_ref().is_some_and(|job| job.replacement) {
            executor.pending = None;
        }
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
}

/// Outcome of requesting a cached keyed job for the current view input.
pub(super) enum CachedJobDecision<K> {
    Cached,
    Waiting { cancelled_previous: bool },
    Cancelled,
    Start { key: K, cancelled_previous: bool },
    Finished { error: Option<String> },
}

/// Apply the common cache-check, cancellation, and stale-result lifecycle for a keyed job.
pub(super) fn request_cached_job<K, T>(
    cache: &mut Option<(K, Result<T, String>)>,
    job: &mut BackgroundJob<K, T>,
    key: K,
    allow_start: bool,
    disconnected: &str,
) -> CachedJobDecision<K>
where
    K: Send + Clone + PartialEq + 'static,
    T: Send + 'static,
{
    if cache.as_ref().is_some_and(|(cached, _)| cached == &key) {
        return CachedJobDecision::Cached;
    }
    if job.is_cancelled_for(&key) {
        return CachedJobDecision::Cancelled;
    }
    *cache = None;
    if job.key() == Some(&key) {
        if let Some((running, result)) = job.poll(disconnected) {
            let error = result.as_ref().err().cloned();
            *cache = Some((running, result));
            return CachedJobDecision::Finished { error };
        }
        return CachedJobDecision::Waiting {
            cancelled_previous: false,
        };
    }
    let cancelled_previous = job.cancel();
    if !allow_start {
        return CachedJobDecision::Waiting { cancelled_previous };
    }
    CachedJobDecision::Start {
        key,
        cancelled_previous,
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
    fn rapid_replacement_coalesces_to_one_worker_and_the_latest_request() {
        use std::sync::{atomic::AtomicUsize, Barrier};

        let mut jobs = BackgroundJob::<usize, usize>::default();
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let runs = Arc::new(AtomicUsize::new(0));
        let first_started = Arc::new(Barrier::new(2));
        let release_first = Arc::new(Barrier::new(2));

        let active_worker = Arc::clone(&active);
        let max_worker = Arc::clone(&max_active);
        let runs_worker = Arc::clone(&runs);
        let started_worker = Arc::clone(&first_started);
        let release_worker = Arc::clone(&release_first);
        jobs.start(0, move |_| {
            runs_worker.fetch_add(1, Ordering::SeqCst);
            let running = active_worker.fetch_add(1, Ordering::SeqCst) + 1;
            max_worker.fetch_max(running, Ordering::SeqCst);
            started_worker.wait();
            release_worker.wait();
            active_worker.fetch_sub(1, Ordering::SeqCst);
            Ok(0)
        });
        first_started.wait();
        assert_eq!(active.load(Ordering::SeqCst), 1);

        for key in 1..64 {
            let active_worker = Arc::clone(&active);
            let max_worker = Arc::clone(&max_active);
            let runs_worker = Arc::clone(&runs);
            jobs.start(key, move |_| {
                runs_worker.fetch_add(1, Ordering::SeqCst);
                let running = active_worker.fetch_add(1, Ordering::SeqCst) + 1;
                max_worker.fetch_max(running, Ordering::SeqCst);
                active_worker.fetch_sub(1, Ordering::SeqCst);
                Ok(key)
            });
        }
        assert_eq!(
            active.load(Ordering::SeqCst),
            1,
            "replacement requests must wait for the running worker"
        );
        release_first.wait();

        let mut completed = None;
        for _ in 0..1000 {
            if let Some(result) = jobs.poll("worker stopped") {
                completed = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let (key, result) = completed.expect("latest queued job did not finish");
        assert_eq!(key, 63);
        assert_eq!(result.unwrap(), 63);
        assert_eq!(
            runs.load(Ordering::SeqCst),
            2,
            "only the running request and the latest queued request should execute"
        );
        assert_eq!(
            max_active.load(Ordering::SeqCst),
            1,
            "a job slot must never run two workers concurrently"
        );
    }

    #[test]
    fn cancellation_discards_queued_work_behind_a_running_worker() {
        use std::sync::{atomic::AtomicUsize, Barrier};

        let mut jobs = BackgroundJob::<usize, usize>::default();
        let runs = Arc::new(AtomicUsize::new(0));
        let first_started = Arc::new(Barrier::new(2));
        let release_first = Arc::new(Barrier::new(2));
        let first_finished = Arc::new(Barrier::new(2));

        let runs_worker = Arc::clone(&runs);
        let started_worker = Arc::clone(&first_started);
        let release_worker = Arc::clone(&release_first);
        let finished_worker = Arc::clone(&first_finished);
        jobs.start(0, move |_| {
            runs_worker.fetch_add(1, Ordering::SeqCst);
            started_worker.wait();
            release_worker.wait();
            finished_worker.wait();
            Ok(0)
        });
        first_started.wait();
        for key in 1..8 {
            let runs_worker = Arc::clone(&runs);
            jobs.start(key, move |_| {
                runs_worker.fetch_add(1, Ordering::SeqCst);
                Ok(key)
            });
        }
        jobs.cancel();
        release_first.wait();
        first_finished.wait();
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert!(jobs.poll("worker stopped").is_none());
    }

    #[test]
    fn cancelling_a_started_job_still_runs_its_worker_without_publishing() {
        use std::sync::{atomic::AtomicBool, Barrier};
        use std::time::{Duration, Instant};

        let mut jobs = BackgroundJob::<usize, usize>::default();
        let gate = Arc::new(Barrier::new(2));
        let worker_gate = Arc::clone(&gate);
        let ran = Arc::new(AtomicBool::new(false));
        let worker_ran = Arc::clone(&ran);
        jobs.start(1, move |_| {
            worker_gate.wait();
            worker_ran.store(true, Ordering::Release);
            Ok(7)
        });
        assert!(jobs.cancel());
        assert!(!jobs.is_busy());
        gate.wait();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ran.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline, "started worker did not run");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(jobs.poll("worker stopped").is_none());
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

    #[test]
    fn generation_token_detects_view_resets() {
        let generation = Arc::new(AtomicU64::new(4));
        let token = GenerationToken::capture(&generation);
        assert!(!token.is_stale());
        generation.fetch_add(1, Ordering::Relaxed);
        assert!(token.is_stale());
    }

    #[test]
    fn cached_job_request_honours_cache_and_previous_cancellation() {
        let mut cache = Some((1usize, Ok(10usize)));
        let mut job = BackgroundJob::<usize, usize>::default();
        assert!(matches!(
            request_cached_job(&mut cache, &mut job, 1, true, "worker stopped"),
            CachedJobDecision::Cached
        ));

        job.start(2, |_| Ok(20));
        let decision = request_cached_job(&mut cache, &mut job, 3, false, "worker stopped");
        assert!(matches!(
            decision,
            CachedJobDecision::Waiting {
                cancelled_previous: true
            }
        ));
        assert!(cache.is_none());
        assert!(job.is_cancelled_for(&2));
    }
}
