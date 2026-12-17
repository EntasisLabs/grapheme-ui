//! Store session.
//!
//! Native targets run the session on a worker thread. The UI thread sends
//! action ids and receives snapshots. A task `apply` notifies
//! [`grapheme_runtime::StoreSession::set_commit_observer`] before the next
//! step, and the worker waits until the UI has accepted that snapshot. The UI
//! presents the frame before acknowledging, so a blocking capability does not
//! freeze Update and `pending` is on screen before `ready`.
//!
//! `wasm32-unknown-unknown` has no threads. [`SessionBridge::spawn`] runs the
//! same commands on the caller. The observer records each step and returns
//! immediately, because waiting for an ack would park the only thread. A
//! frame-loop invoke is not pumped inside that frame: it is queued behind
//! `requestAnimationFrame`, so the browser paints the current view before the
//! task body runs. A synchronous [`crate::GraphemeSurface::invoke_action`]
//! still pumps immediately, because its caller is waiting. Queued snapshots
//! are projected one frame at a time after the body returns.

use std::collections::VecDeque;
#[cfg(target_arch = "wasm32")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::thread::{self, JoinHandle};
use std::time::Duration;

use web_time::Instant;

use grapheme_runtime::{AppSnapshot, StoreCommit};
use grapheme_sdk::{GraphemeSdkError, GraphemeStoreSession};
use rndr_core::{NopWake, Wake};
use serde_json::Value as JsonValue;

use crate::error::GraphemeUiError;

struct Job {
    id: String,
    payload: Option<JsonValue>,
}

enum Cmd {
    Invoke(Job),
    AppSnapshot,
    Checkout,
    Checkin(Box<GraphemeStoreSession>),
    Shutdown,
}

struct Finished {
    result: Result<StoreCommit, GraphemeSdkError>,
    snapshot: Result<AppSnapshot, GraphemeSdkError>,
    /// Interpreter time for this invoke. [`Duration::ZERO`] when the worker
    /// was not asked to time evals.
    eval_time: Duration,
}

enum Event {
    /// A task commit is visible. The worker waits for an ack before continuing.
    Step {
        snapshot: AppSnapshot,
        eval_time: Duration,
    },
    Finished(Box<Finished>),
    Snapshot {
        result: Result<AppSnapshot, GraphemeSdkError>,
        eval_time: Duration,
    },
    CheckedOut(Box<GraphemeStoreSession>),
}

/// What the UI thread should do with one worker message.
///
/// Snapshots are already owned. Boxing them would not change the channel,
/// and the extra `status` field on a commit pushed the variant over clippy's
/// size threshold.
#[allow(clippy::large_enum_variant)]
pub(crate) enum WorkerEvent {
    /// Project this snapshot, then let the frame end before the task continues.
    Step(AppSnapshot),
    /// An invoke finished. `snapshot` is the view after it, when evaluation worked.
    Done {
        result: Result<StoreCommit, GraphemeSdkError>,
        snapshot: Option<AppSnapshot>,
    },
}

pub(crate) struct SessionBridge {
    cmds: Sender<Cmd>,
    events: Receiver<Event>,
    acks: Sender<()>,
    /// Native worker. Wasm runs [`InlineSession`] on the caller instead.
    #[cfg(not(target_arch = "wasm32"))]
    join: Option<JoinHandle<()>>,
    /// Session state for the caller-thread pump. Unused on native targets.
    #[cfg(target_arch = "wasm32")]
    inline: Mutex<InlineSession>,
    /// Set while [`SessionBridge::checkout`] has the session on this thread.
    local: Option<GraphemeStoreSession>,
    queue: VecDeque<Job>,
    inflight: bool,
    /// The UI projected a step and has not yet let the worker continue.
    ack_owed: bool,
    /// The worker is past an ack and may be inside a capability. Do not block
    /// Update waiting for it.
    awaiting_capability: bool,
    /// A frame-loop invoke is sitting in `cmds` until the browser paints.
    #[cfg(target_arch = "wasm32")]
    pump_scheduled: AtomicBool,
    /// Interpreter time of the snapshot most recently delivered to the UI.
    last_eval: Duration,
    /// Invokes that finished while [`SessionBridge::checkout`] waited. The
    /// next drain hands them out so their commits and trees are not lost.
    parked: VecDeque<WorkerEvent>,
    wake: WakeCell,
}

type WakeCell = Arc<Mutex<Arc<dyn Wake>>>;

/// Worker side of the event channel. A step or a finished invoke also wakes
/// the window, so it is drained without waiting for input. Replies the UI is
/// already blocked on (snapshot, checkout) do not wake, or an idle window
/// would schedule a frame for every frame.
#[derive(Clone)]
struct Outbox {
    events: Sender<Event>,
    wake: WakeCell,
}

impl Outbox {
    fn send(&self, event: Event) -> bool {
        let wakes = matches!(event, Event::Step { .. } | Event::Finished(_));
        let sent = self.events.send(event).is_ok();
        if sent && wakes {
            let wake = Arc::clone(&self.wake.lock().unwrap_or_else(|err| err.into_inner()));
            wake.wake();
        }
        sent
    }
}

impl SessionBridge {
    pub(crate) fn spawn(session: GraphemeStoreSession) -> Result<Self, GraphemeUiError> {
        Self::spawn_with::<false>(session)
    }

    /// Same as [`Self::spawn`], and the worker records interpreter time.
    ///
    /// The untimed worker never calls [`Instant::now`]. Guest mounts use this
    /// so a budget can see eval time. The normal surface does not.
    pub(crate) fn spawn_timed(session: GraphemeStoreSession) -> Result<Self, GraphemeUiError> {
        Self::spawn_with::<true>(session)
    }

    fn spawn_with<const TIMED: bool>(
        session: GraphemeStoreSession,
    ) -> Result<Self, GraphemeUiError> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let (ack_tx, ack_rx) = mpsc::channel();
        let wake: WakeCell = Arc::new(Mutex::new(Arc::new(NopWake)));
        let outbox = Outbox {
            events: event_tx,
            wake: Arc::clone(&wake),
        };
        #[cfg(not(target_arch = "wasm32"))]
        let join = thread::Builder::new()
            .name("grapheme-session".into())
            .spawn(move || worker::<TIMED>(session, cmd_rx, outbox, ack_rx))
            .map_err(|err| {
                GraphemeUiError::Usage(format!("failed to start the session thread: {err}"))
            })?;
        #[cfg(target_arch = "wasm32")]
        let inline = {
            let acks = Arc::new(Mutex::new(ack_rx));
            let acked = Arc::new(Mutex::new(Duration::ZERO));
            let mut session = session;
            install_observer::<TIMED>(
                &mut session,
                outbox.clone(),
                Arc::clone(&acks),
                Arc::clone(&acked),
            );
            Mutex::new(InlineSession {
                timed: TIMED,
                slot: Some(session),
                cmds: cmd_rx,
                acks,
                acked,
                outbox,
            })
        };
        Ok(Self {
            cmds: cmd_tx,
            events: event_rx,
            acks: ack_tx,
            #[cfg(not(target_arch = "wasm32"))]
            join: Some(join),
            #[cfg(target_arch = "wasm32")]
            inline,
            local: None,
            queue: VecDeque::new(),
            inflight: false,
            ack_owed: false,
            awaiting_capability: false,
            #[cfg(target_arch = "wasm32")]
            pump_scheduled: AtomicBool::new(false),
            last_eval: Duration::ZERO,
            parked: VecDeque::new(),
            wake,
        })
    }

    /// Wake the window when the worker sends an event. Until this is set the
    /// worker wakes nothing, which suits headless runs that pump frames.
    pub(crate) fn set_wake(&self, wake: Arc<dyn Wake>) {
        *self.wake.lock().unwrap_or_else(|err| err.into_inner()) = wake;
    }

    /// Interpreter time of the last snapshot this bridge handed the UI.
    pub(crate) fn last_eval_time(&self) -> Duration {
        self.last_eval
    }

    /// Record time measured around `StoreSession::mount`, before the worker starts.
    pub(crate) fn seed_eval_time(&mut self, eval_time: Duration) {
        self.last_eval = eval_time;
    }

    pub(crate) fn inflight(&self) -> bool {
        self.inflight
    }

    pub(crate) fn has_work(&self) -> bool {
        self.inflight || !self.queue.is_empty() || !self.parked.is_empty()
    }

    /// Move a checked-out session back to the worker.
    pub(crate) fn ensure_checked_in(&mut self) -> Result<(), GraphemeUiError> {
        if let Some(session) = self.local.take() {
            self.send(Cmd::Checkin(Box::new(session)))?;
        }
        Ok(())
    }

    /// Block until the worker is idle and return the session on this thread.
    ///
    /// Steps are acknowledged immediately so a running task can finish. The
    /// caller is not the frame loop; dropping the borrow does not send the
    /// session back. The next drain or invoke checks it in.
    pub(crate) fn checkout(&mut self) -> Result<&mut GraphemeStoreSession, GraphemeUiError> {
        if self.local.is_none() {
            // A task step may be parked waiting for this thread to ack.
            self.ack_now();
            self.send(Cmd::Checkout)?;
            loop {
                match self.recv_raw()? {
                    Event::Step { eval_time, .. } => {
                        self.last_eval = eval_time;
                        let _ = self.acks.send(());
                        self.ack_owed = false;
                    }
                    Event::Finished(finished) => {
                        let done = self.interpret(Event::Finished(finished))?;
                        self.parked.push_back(done);
                    }
                    Event::CheckedOut(session) => {
                        self.local = Some(*session);
                        break;
                    }
                    Event::Snapshot { eval_time, .. } => {
                        self.last_eval = eval_time;
                    }
                }
            }
        }
        Ok(self.local.as_mut().expect("just checked out"))
    }

    pub(crate) fn enqueue(&mut self, id: String, payload: Option<JsonValue>) {
        self.queue.push_back(Job { id, payload });
    }

    pub(crate) fn dispatch(&mut self) -> Result<(), GraphemeUiError> {
        self.dispatch_invoke(false)
    }

    /// [`Self::dispatch`] for the frame loop.
    ///
    /// On wasm the invoke runs after the browser paints this frame. Native
    /// behavior is [`Self::dispatch`]: the worker is already blocked in `recv`.
    pub(crate) fn dispatch_for_frame(&mut self) -> Result<(), GraphemeUiError> {
        self.dispatch_invoke(true)
    }

    #[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
    fn dispatch_invoke(&mut self, after_paint: bool) -> Result<(), GraphemeUiError> {
        if self.inflight {
            return Ok(());
        }
        let Some(job) = self.queue.pop_front() else {
            return Ok(());
        };
        self.inflight = true;
        self.awaiting_capability = false;
        #[cfg(target_arch = "wasm32")]
        if crate::schedule::defer_until_after_paint(true, after_paint) {
            let wake = Arc::clone(&self.wake);
            if crate::schedule::after_next_paint(move || {
                let wake = wake.lock().unwrap_or_else(|err| err.into_inner());
                wake.wake();
            }) {
                self.pump_scheduled.store(true, Ordering::Release);
                return self.cmds.send(Cmd::Invoke(job)).map_err(|_| stopped());
            }
        }
        self.send(Cmd::Invoke(job))
    }

    /// If the previous frame parked on a task step, let the worker continue
    /// into the next step or capability. Update must not block after this.
    ///
    /// On wasm, an invoke queued by the previous frame runs here, which is
    /// after that frame painted.
    pub(crate) fn prepare_frame(&mut self) {
        #[cfg(target_arch = "wasm32")]
        self.run_scheduled_pump();
        if self.ack_owed {
            // Wasm already finished the task on the caller. An ack would sit
            // unread on the channel. The flag still switches the next poll to
            // `try_recv`, so a queued step is taken without parking.
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = self.acks.send(());
            }
            self.ack_owed = false;
            self.awaiting_capability = true;
        }
    }

    /// The frame will present `step` before the worker is allowed to continue.
    pub(crate) fn defer_ack(&mut self) {
        self.ack_owed = true;
        self.awaiting_capability = false;
    }

    /// Used by the synchronous `invoke_action` path, which waits for the task.
    ///
    /// Sends an ack only when a previous frame left the worker parked on a step.
    pub(crate) fn ack_now(&mut self) {
        if self.ack_owed {
            self.release_worker();
        }
    }

    /// Let the worker leave the commit observer. Call this once per `Step`
    /// received on the synchronous path; the worker is waiting on this ack.
    pub(crate) fn release_worker(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = self.acks.send(());
        }
        self.ack_owed = false;
        self.awaiting_capability = false;
    }

    /// Next worker message. `Ok(None)` means a capability is still running and
    /// this Update should return so the frame can be presented.
    pub(crate) fn poll_frame_event(&mut self) -> Result<Option<WorkerEvent>, GraphemeUiError> {
        if let Some(done) = self.parked.pop_front() {
            return Ok(Some(done));
        }
        #[cfg(target_arch = "wasm32")]
        if self.pump_scheduled.load(Ordering::Acquire) {
            return Ok(None);
        }
        if !self.has_work() {
            return Ok(None);
        }
        if self.awaiting_capability {
            match self.events.try_recv() {
                Ok(event) => self.interpret(event).map(Some),
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => Err(stopped()),
            }
        } else {
            let event = self.recv_raw()?;
            self.interpret(event).map(Some)
        }
    }

    /// Block until the worker sends something. For `invoke_action`.
    pub(crate) fn recv_worker_event(&mut self) -> Result<WorkerEvent, GraphemeUiError> {
        if let Some(done) = self.parked.pop_front() {
            return Ok(done);
        }
        let event = self.recv_raw()?;
        self.interpret(event)
    }

    pub(crate) fn current_snapshot(&mut self) -> Result<AppSnapshot, GraphemeUiError> {
        let snapshot = self.read_snapshot();
        if snapshot.is_ok() {
            self.drop_parked_snapshots();
        }
        snapshot
    }

    /// A fresh snapshot supersedes the trees of parked invokes; keep their commits.
    fn drop_parked_snapshots(&mut self) {
        for event in &mut self.parked {
            if let WorkerEvent::Done { snapshot, .. } = event {
                *snapshot = None;
            }
        }
    }

    fn read_snapshot(&mut self) -> Result<AppSnapshot, GraphemeUiError> {
        if let Some(session) = self.local.as_mut() {
            let started = Instant::now();
            let result = session.app_snapshot().map_err(Into::into);
            self.last_eval = started.elapsed();
            return result;
        }
        self.send(Cmd::AppSnapshot)?;
        match self.recv_raw()? {
            Event::Snapshot { result, eval_time } => {
                self.last_eval = eval_time;
                result.map_err(Into::into)
            }
            Event::CheckedOut(session) => {
                self.local = Some(*session);
                Err(GraphemeUiError::Usage(
                    "session thread returned the session instead of a snapshot".into(),
                ))
            }
            Event::Step {
                snapshot,
                eval_time,
            } => {
                self.last_eval = eval_time;
                Ok(snapshot)
            }
            Event::Finished(finished) => {
                self.last_eval = finished.eval_time;
                finished.snapshot.map_err(Into::into)
            }
        }
    }

    fn interpret(&mut self, event: Event) -> Result<WorkerEvent, GraphemeUiError> {
        match event {
            Event::Step {
                snapshot,
                eval_time,
            } => {
                self.last_eval = eval_time;
                Ok(WorkerEvent::Step(snapshot))
            }
            Event::Finished(finished) => {
                self.last_eval = finished.eval_time;
                self.inflight = false;
                self.awaiting_capability = false;
                self.ack_owed = false;
                if finished.result.is_err() {
                    self.queue.clear();
                }
                Ok(WorkerEvent::Done {
                    result: finished.result,
                    snapshot: finished.snapshot.ok(),
                })
            }
            Event::Snapshot { result, eval_time } => {
                self.last_eval = eval_time;
                match result {
                    Ok(snap) => Ok(WorkerEvent::Step(snap)),
                    Err(err) => Err(err.into()),
                }
            }
            Event::CheckedOut(session) => {
                self.local = Some(*session);
                Err(GraphemeUiError::Usage(
                    "session thread checked out during a drain".into(),
                ))
            }
        }
    }

    fn send(&self, cmd: Cmd) -> Result<(), GraphemeUiError> {
        self.cmds.send(cmd).map_err(|_| stopped())?;
        // The native worker is already blocked in `recv`. On wasm nothing else
        // will run the command, so pump it before the caller waits for an event.
        #[cfg(target_arch = "wasm32")]
        self.pump();
        Ok(())
    }

    fn recv_raw(&mut self) -> Result<Event, GraphemeUiError> {
        #[cfg(target_arch = "wasm32")]
        {
            // `recv` parks when the queue is empty, and parking panics on
            // wasm32-unknown-unknown. The pump runs before this, so an event
            // is either queued or the command produced nothing.
            match self.events.try_recv() {
                Ok(event) => Ok(event),
                Err(TryRecvError::Empty) => {
                    Err(GraphemeUiError::Usage("session produced no event".into()))
                }
                Err(TryRecvError::Disconnected) => Err(stopped()),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.events.recv().map_err(|_| stopped())
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn pump(&self) {
        self.pump_scheduled.store(false, Ordering::Release);
        self.inline
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .pump();
    }

    /// Run an invoke that was waiting for a paint. A synchronous caller uses
    /// this so it does not observe an empty event queue.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn run_scheduled_pump(&mut self) {
        if self.pump_scheduled.swap(false, Ordering::AcqRel) {
            self.pump();
        }
    }
}

impl Drop for SessionBridge {
    fn drop(&mut self) {
        // Close the ack channel rather than sending one ack. A task step the
        // UI has not received yet (still in `events`) leaves `ack_owed` false
        // while the worker already waits for its ack; with the channel closed
        // every pending and later step wait returns, the task runs to its end,
        // and the worker sees Shutdown. Without this the join below can hang.
        let (closed, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.acks, closed));
        let _ = self.cmds.send(Cmd::Shutdown);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
        #[cfg(target_arch = "wasm32")]
        self.pump();
    }
}

fn stopped() -> GraphemeUiError {
    GraphemeUiError::Usage("grapheme session thread stopped".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn worker<const TIMED: bool>(
    mut session: GraphemeStoreSession,
    cmds: Receiver<Cmd>,
    events: Outbox,
    acks: Receiver<()>,
) {
    let acks = Arc::new(Mutex::new(acks));
    let acked = Arc::new(Mutex::new(Duration::ZERO));
    install_observer::<TIMED>(
        &mut session,
        events.clone(),
        Arc::clone(&acks),
        Arc::clone(&acked),
    );
    let mut slot = Some(session);
    while let Ok(cmd) = cmds.recv() {
        if !apply::<TIMED>(&mut slot, cmd, &events, &acks, &acked) {
            break;
        }
    }
}

/// One command. `false` means the worker should stop, matching the old `break`.
fn apply<const TIMED: bool>(
    slot: &mut Option<grapheme_sdk::GraphemeStoreSession>,
    cmd: Cmd,
    events: &Outbox,
    acks: &Arc<Mutex<Receiver<()>>>,
    acked: &Arc<Mutex<Duration>>,
) -> bool {
    match cmd {
        Cmd::Shutdown => false,
        Cmd::Checkin(mut session) => {
            install_observer::<TIMED>(
                &mut session,
                events.clone(),
                Arc::clone(acks),
                Arc::clone(acked),
            );
            *slot = Some(*session);
            true
        }
        Cmd::Checkout => {
            if let Some(mut session) = slot.take() {
                session.set_commit_observer(None);
                events.send(Event::CheckedOut(Box::new(session)))
            } else {
                true
            }
        }
        Cmd::AppSnapshot => {
            let started = mark::<TIMED>();
            let result = match slot.as_mut() {
                Some(session) => session.app_snapshot(),
                None => Err(GraphemeSdkError::Contract("session is checked out".into())),
            };
            let eval_time = since::<TIMED>(started);
            events.send(Event::Snapshot { result, eval_time })
        }
        Cmd::Invoke(job) => {
            let Some(session) = slot.as_mut() else {
                let err = GraphemeSdkError::Contract("session is checked out".into());
                let _ = events.send(Event::Finished(Box::new(Finished {
                    result: Err(err),
                    snapshot: Err(GraphemeSdkError::Contract("session is checked out".into())),
                    eval_time: Duration::ZERO,
                })));
                return true;
            };
            *lock_time(acked) = Duration::ZERO;
            let started = mark::<TIMED>();
            let result = session.invoke_action(&job.id, job.payload);
            // Waiting for the UI to accept a step is not interpreter time.
            let invoke_time = since::<TIMED>(started).saturating_sub(*lock_time(acked));
            let started = mark::<TIMED>();
            let snapshot = session.app_snapshot();
            let eval_time = invoke_time.max(since::<TIMED>(started));
            events.send(Event::Finished(Box::new(Finished {
                result,
                snapshot,
                eval_time,
            })))
        }
    }
}

/// Caller-thread session. Commands are pumped from [`SessionBridge::send`]
/// because a blocking `recv` on an empty channel panics on wasm.
#[cfg(target_arch = "wasm32")]
struct InlineSession {
    timed: bool,
    slot: Option<grapheme_sdk::GraphemeStoreSession>,
    cmds: Receiver<Cmd>,
    acks: Arc<Mutex<Receiver<()>>>,
    acked: Arc<Mutex<Duration>>,
    outbox: Outbox,
}

#[cfg(target_arch = "wasm32")]
impl InlineSession {
    fn pump(&mut self) {
        loop {
            let cmd = match self.cmds.try_recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            };
            let keep = if self.timed {
                apply::<true>(&mut self.slot, cmd, &self.outbox, &self.acks, &self.acked)
            } else {
                apply::<false>(&mut self.slot, cmd, &self.outbox, &self.acks, &self.acked)
            };
            if !keep {
                break;
            }
        }
    }
}

fn lock_time(time: &Mutex<Duration>) -> std::sync::MutexGuard<'_, Duration> {
    time.lock().unwrap_or_else(|err| err.into_inner())
}

fn mark<const TIMED: bool>() -> Option<Instant> {
    if TIMED { Some(Instant::now()) } else { None }
}

fn since<const TIMED: bool>(start: Option<Instant>) -> Duration {
    if TIMED {
        start.map(|start| start.elapsed()).unwrap_or(Duration::ZERO)
    } else {
        Duration::ZERO
    }
}

fn install_observer<const TIMED: bool>(
    session: &mut GraphemeStoreSession,
    events: Outbox,
    acks: Arc<Mutex<Receiver<()>>>,
    acked: Arc<Mutex<Duration>>,
) {
    session.set_commit_observer(Some(Arc::new(move |runtime, _revision| {
        let started = mark::<TIMED>();
        if let Ok(snapshot) = runtime.app_snapshot() {
            let eval_time = since::<TIMED>(started);
            if !events.send(Event::Step {
                snapshot,
                eval_time,
            }) {
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let waited = mark::<TIMED>();
                let guard = acks.lock().unwrap_or_else(|err| err.into_inner());
                let _ = guard.recv();
                *lock_time(&acked) += since::<TIMED>(waited);
            }
            // The caller is inside this invoke. Parking on the ack would wait
            // for a send that cannot run until the invoke returns. Hold the
            // channels so this stays an `Fn` and the parameters stay used.
            #[cfg(target_arch = "wasm32")]
            {
                let _ = (&acks, &acked);
            }
        }
    })));
}
