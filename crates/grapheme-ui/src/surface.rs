//! Mount a Grapheme UI glyph into an rndr world.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use std::path::Path;

use grapheme_runtime::{AppSnapshot, StoreCommit, ViewAction};
use grapheme_sdk::{GraphemeEngine, GraphemeSdkError, GraphemeStoreSession};

use crate::bridge::{SessionBridge, WorkerEvent};
use crate::engine::SurfaceBuilder;
use crate::load::{Diagnostic, format_diagnostic};
use rndr_core::{
    App, Color, Entity, Label, Layout, Schedule, Semantics, Size, World, despawn, set_parent,
    take_action_intents_matching,
};
use rndr_ui::controls::host_intent;
use rndr_view::{PayloadValue, RoutedEvent};
use serde_json::{Map as JsonMap, Value as JsonValue};

use crate::engine::SnapshotGate;
use crate::error::GraphemeUiError;
use crate::project::{self, Projection};
use crate::registry::{self, AdapterRegistry};

/// Host veto for one action id, used by guests to apply derived-edge checks.
///
/// `Ok` lets the action run. `Err` skips that action and records the message.
pub(crate) type BeforeJob = Arc<dyn Fn(&ViewAction) -> Result<(), String> + Send + Sync>;

/// Marker + identity for a projected View IR node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphemeNode {
    /// Stable View IR node key (RFC-0007 I.1 / I.3).
    pub key: String,
    /// Semantic role from View IR (`button`, `text`, `group`, …).
    pub role: Option<String>,
}

impl rndr_core::Component for GraphemeNode {}

/// One projected node, for tests and accessibility checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedNode {
    /// View IR key.
    pub key: String,
    /// View IR role, if any.
    pub role: Option<String>,
    /// rndr entity currently backing the node.
    pub entity: Entity,
}

/// View IR key of the dev-loop error overlay. Not part of the program's tree.
pub const ERROR_OVERLAY_KEY: &str = "__grapheme_error_overlay";

/// A Grapheme UI glyph mounted under an rndr parent.
///
/// Use this for both shapes in model A:
/// - **Full app:** the window's root content is a surface.
/// - **Embed:** an rndr component hosts the surface as a child.
pub struct GraphemeSurface {
    /// Store session, on a worker thread. The UI thread sends actions and
    /// applies the snapshots that come back.
    bridge: SessionBridge,
    glyph: String,
    /// Host-owned container under the caller's parent.
    root: Entity,
    projection: Projection,
    last: Option<AppSnapshot>,
    /// View IR root exported on demand. Projection does not build it.
    ir_export: Option<JsonValue>,
    /// Catalog document used to compile this surface, including reloads.
    catalog: String,
    /// Adapters that project the evaluated tree and drain its events.
    registry: AdapterRegistry,
    /// Banner shown over the last good tree when a reload fails to compile.
    overlay: Option<Entity>,
    /// Guest budget gate. Unset on a normal surface, so projection does not call it.
    gate: Option<SnapshotGate>,
    /// When set, [`Self::drain_actions`] records each job it enqueues.
    trace_jobs: bool,
    traced_jobs: Vec<(String, Option<JsonValue>)>,
    /// Optional per-action veto. Unset on a normal surface.
    before_job: Option<BeforeJob>,
    /// Vetoes from the latest drain, as `(op, message)`.
    job_denials: Vec<(String, String)>,
}

impl GraphemeSurface {
    /// Compile `source`, mount its UI glyph (or `glyph` if given), and project
    /// the first snapshot under `parent`.
    ///
    /// Uses a default engine. Pass a policy, host, interceptor, or module
    /// registry through [`Self::builder`].
    pub fn mount(
        world: &mut World,
        parent: Entity,
        source: &str,
        glyph: Option<&str>,
    ) -> Result<Self, GraphemeUiError> {
        Self::builder().mount(world, parent, source, glyph)
    }

    /// Start a [`SurfaceBuilder`] for host engine configuration.
    pub fn builder() -> SurfaceBuilder {
        SurfaceBuilder::new()
    }
}

impl SurfaceBuilder {
    /// Compile `source` with this engine configuration and project the glyph.
    pub fn mount(
        mut self,
        world: &mut World,
        parent: Entity,
        source: &str,
        glyph: Option<&str>,
    ) -> Result<GraphemeSurface, GraphemeUiError> {
        if let Some((line, column)) = crate::registry::retired_catalog_in_source(source) {
            return Err(GraphemeUiError::Usage(format!(
                "{line}:{column}: {}",
                crate::registry::retired_catalog_diagnostic()
            )));
        }
        let timed = self.evals_are_timed();
        let gate = self.take_gate();
        let catalog = self.catalog_document();
        let registry = self.adapters().clone();
        let engine = self.engine()?;
        let mut session = engine.store_session(source)?;
        // The projector reads `snapshot.tree`. Building the JSON export here
        // would put it back on every snapshot and click.
        session.set_export_ir(false);
        // Only guest mounts time this call. The normal surface never reads the clock.
        let started = timed.then(Instant::now);
        let snapshot = session.mount(glyph)?;
        let eval_time = started.map(|start| start.elapsed()).unwrap_or_default();
        let mut bridge = if timed {
            SessionBridge::spawn_timed(session)?
        } else {
            SessionBridge::spawn(session)?
        };
        bridge.seed_eval_time(eval_time);
        let root = world.spawn((Layout {
            width: Size::Fill,
            height: Size::Hug,
            ..Layout::column()
        },));
        set_parent(world, root, parent);
        let mut surface = GraphemeSurface {
            bridge,
            glyph: snapshot.glyph.clone(),
            root,
            projection: Projection::new(),
            last: None,
            ir_export: None,
            catalog,
            registry,
            overlay: None,
            gate,
            trace_jobs: false,
            traced_jobs: Vec::new(),
            before_job: None,
            job_denials: Vec::new(),
        };
        surface.project_snapshot(world, snapshot)?;
        Ok(surface)
    }
}

impl GraphemeSurface {
    /// Surface container entity (child of the host parent).
    pub fn root(&self) -> Entity {
        self.root
    }

    /// Mounted UI glyph name.
    pub fn glyph(&self) -> &str {
        &self.glyph
    }

    /// Latest app snapshot, if synced at least once.
    pub fn snapshot(&self) -> Option<&AppSnapshot> {
        self.last.as_ref()
    }

    /// Store session for headless `invoke` / `query` alongside the surface.
    ///
    /// The session normally lives on the surface's worker thread. This checks
    /// it out onto the caller, waiting until any in-flight invoke finishes.
    /// The next [`Self::drain_actions`], [`Self::invoke_action`], or
    /// [`Self::sync`] sends it back.
    pub fn session(&mut self) -> &mut GraphemeStoreSession {
        self.bridge
            .checkout()
            .expect("grapheme session thread stopped")
    }

    /// True while a store action is running on the worker or queued behind one.
    /// Wake the window whenever the session worker sends a step or a result.
    pub(crate) fn set_wake(&self, wake: std::sync::Arc<dyn rndr_core::Wake>) {
        self.bridge.set_wake(wake);
    }

    pub(crate) fn has_work(&self) -> bool {
        self.bridge.has_work()
    }

    /// Recompile `source` and migrate the running session (RFC-0007 A.9).
    ///
    /// A compile failure leaves the last good tree in place and shows an
    /// in-window overlay with `file`, line, column and the diagnostic.
    /// The next successful save clears the overlay. `file` is the path named
    /// on the overlay; it is not read.
    pub fn reload_source(
        &mut self,
        world: &mut World,
        source: &str,
        file: Option<&Path>,
    ) -> Result<(), GraphemeUiError> {
        if let Some((line, column)) = crate::registry::retired_catalog_in_source(source) {
            self.show_overlay(
                world,
                &Diagnostic {
                    message: crate::registry::retired_catalog_diagnostic(),
                    file: file.map(|path| path.display().to_string()),
                    line: Some(line),
                    column: Some(column),
                },
            );
            return Ok(());
        }
        if crate::registry::catalog_id_retired(&self.catalog) {
            self.show_overlay(
                world,
                &Diagnostic {
                    message: crate::registry::retired_catalog_diagnostic(),
                    file: file.map(|path| path.display().to_string()),
                    line: None,
                    column: None,
                },
            );
            return Ok(());
        }
        let engine = GraphemeEngine::builder()
            .element_catalog(&self.catalog)?
            .build();
        match engine.compile_artifact(source) {
            Ok(artifact) => {
                self.session().reload(artifact)?;
                self.clear_overlay(world);
                if let Err(err) = self.sync(world) {
                    self.show_overlay(
                        world,
                        &Diagnostic {
                            message: err.to_string(),
                            file: file.map(|path| path.display().to_string()),
                            line: None,
                            column: None,
                        },
                    );
                }
                Ok(())
            }
            Err(err) => {
                let diagnostic = diagnostic_from_sdk(&err, file);
                self.show_overlay(world, &diagnostic);
                Ok(())
            }
        }
    }

    pub(crate) fn show_overlay(&mut self, world: &mut World, diagnostic: &Diagnostic) {
        self.clear_overlay(world);
        let text = format_diagnostic(diagnostic);
        let entity = world.spawn((
            Layout {
                width: Size::Fill,
                height: Size::Hug,
                padding: 12.0,
                ..Layout::column()
            },
            Color::rgb(0.45, 0.12, 0.14),
            Label::new(text.clone()),
            Semantics {
                name: Some(text),
                description: String::new(),
                readonly: true,
            },
            GraphemeNode {
                key: ERROR_OVERLAY_KEY.to_string(),
                role: Some("text".into()),
            },
        ));
        set_parent(world, entity, self.root);
        self.projection
            .entities
            .insert(ERROR_OVERLAY_KEY.to_string(), entity);
        self.overlay = Some(entity);
    }

    fn clear_overlay(&mut self, world: &mut World) {
        self.projection.entities.remove(ERROR_OVERLAY_KEY);
        if let Some(entity) = self.overlay.take()
            && world.is_alive(entity)
        {
            despawn(world, entity);
        }
    }

    /// Re-evaluate the glyph and reconcile rndr entities with View IR.
    ///
    /// While a task is in flight this returns the snapshot already projected
    /// for the latest commit, so a caller does not block on the capability.
    pub fn sync(&mut self, world: &mut World) -> Result<&AppSnapshot, GraphemeUiError> {
        self.bridge.ensure_checked_in()?;
        if self.bridge.inflight() {
            return Ok(self.last.as_ref().expect("mounted before sync"));
        }
        let snapshot = self.bridge.current_snapshot()?;
        self.project_snapshot(world, snapshot)?;
        self.last
            .as_ref()
            .ok_or_else(|| GraphemeUiError::Usage("snapshot was not projected".into()))
    }

    /// Catalog document this surface compiles reloads with.
    pub(crate) fn catalog(&self) -> &str {
        &self.catalog
    }

    /// Move a checked-out session back to the worker.
    pub(crate) fn ensure_session(&mut self) -> Result<(), GraphemeUiError> {
        self.bridge.ensure_checked_in()
    }

    /// Record drained jobs so a guest can put them on the action log.
    pub(crate) fn set_trace_jobs(&mut self, on: bool) {
        self.trace_jobs = on;
        if on {
            self.traced_jobs.clear();
        }
    }

    pub(crate) fn take_traced_jobs(&mut self) -> Vec<(String, Option<JsonValue>)> {
        std::mem::take(&mut self.traced_jobs)
    }

    /// Install a per-action veto for the next drains. `None` clears it.
    pub(crate) fn set_before_job(&mut self, check: Option<BeforeJob>) {
        self.before_job = check;
    }

    pub(crate) fn take_job_denials(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.job_denials)
    }

    /// Swap in `artifact` and re-project, honoring the snapshot gate.
    /// With `restore`, the checkpoint's field values are put back after the
    /// migration and before the projection.
    ///
    /// A gate rejection leaves the previously projected tree in place.
    pub(crate) fn reload_artifact(
        &mut self,
        world: &mut World,
        artifact: grapheme_artifact::ArtifactEnvelope,
        restore: Option<&grapheme_runtime::StoreCheckpoint>,
    ) -> Result<(), GraphemeUiError> {
        let session = self.session();
        session.reload(artifact)?;
        if let Some(checkpoint) = restore {
            session.restore(checkpoint);
        }
        match self.sync(world) {
            Ok(_) => Ok(()),
            Err(GraphemeUiError::Usage(message)) if message.contains("not projected") => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// Projected nodes currently in the world (sorted by key).
    pub fn projected_nodes(&self, world: &World) -> Vec<ProjectedNode> {
        project::projected_nodes(&self.projection, world)
    }

    /// Invoke a Grapheme action id (same path a button click uses), then sync.
    ///
    /// Passes no payload. An action that requires one fails the same way a
    /// headless session does. The call blocks until the action finishes,
    /// including a task capability. Each task `apply` is projected onto
    /// `world` before the task continues. The frame loop should use
    /// [`Self::drain_actions`] instead, which returns while a capability runs
    /// so the window can paint.
    pub fn invoke_action(
        &mut self,
        world: &mut World,
        id: &str,
    ) -> Result<StoreCommit, GraphemeUiError> {
        self.finish_queued(world)?;
        self.bridge.enqueue(id.to_string(), None);
        let mut commits = self.finish_queued(world)?;
        commits
            .pop()
            .ok_or_else(|| GraphemeUiError::Usage(format!("invoke produced no commit for '{id}'")))
    }

    /// Drain rndr events owned by this surface.
    ///
    /// Each registered [`rndr_view::EventRoute`] is read: `SwitchChanged`,
    /// checkbox `SelectionChange`, `SliderChange`, and button `ActionIntent`
    /// clicks. The widget entity selects the bound action. The route's payload
    /// is the `invoke_action` payload (`{ "value": ... }` for a change, none
    /// for a click). `TextChanged` on a projected text field is the same path.
    ///
    /// [`HostIntent::Command`] tokens are a deprecated compatibility shim.
    /// A click already claimed by the entity route is not invoked again. A
    /// token that no route claimed is still resolved, so a host that matches
    /// tokens keeps working until the built-ins finish migrating.
    ///
    /// Each successful invoke is synced before the next id runs. A later id
    /// can go stale when an earlier invoke rebinds that action (its epoch
    /// moved). Syncing first keeps the widget tree and the command map on the
    /// store, so a click after this error uses the new id. The same outcome
    /// is stored as [`DrainStatus`] for hosts that drain from an Update system.
    ///
    /// Invokes run on the surface's session thread, one at a time. A click
    /// that arrives while a task is running is queued and starts only after
    /// that task finishes (it is not dropped and it does not run beside it).
    /// The queued value is the action id resolved when the intent was drained.
    /// If an earlier invoke rebinds that id, the queued invoke fails with
    /// [`GraphemeUiError::StaleAction`] and [`DrainStatus`] records the error
    /// the same way two intents in one frame do.
    ///
    /// A task `apply` is projected and this call returns before the task
    /// continues, so the frame can paint that commit (the `Loading…` state)
    /// while a later capability is still running. The next Update acknowledges
    /// the step and the task proceeds. A mutation, which commits once, still
    /// finishes inside this call.
    pub fn drain_actions(
        &mut self,
        world: &mut World,
    ) -> Result<Vec<StoreCommit>, GraphemeUiError> {
        self.bridge.ensure_checked_in()?;
        self.bridge.prepare_frame();
        self.job_denials.clear();
        for (id, payload) in self.collect_jobs(world) {
            if let Some(denial) = self.deny_job(&id) {
                self.job_denials.push(denial);
                continue;
            }
            if self.trace_jobs {
                self.traced_jobs.push((id.clone(), payload.clone()));
            }
            self.bridge.enqueue(id, payload);
        }
        let mut commits = Vec::new();
        let outcome = loop {
            if let Err(err) = self.bridge.dispatch() {
                break Err(err);
            }
            if !self.bridge.has_work() {
                break Ok(());
            }
            let Some(event) = self.bridge.poll_frame_event()? else {
                break Ok(());
            };
            match event {
                WorkerEvent::Step(snapshot) => {
                    if let Err(err) = self.project_snapshot(world, snapshot) {
                        break Err(err);
                    }
                    self.bridge.defer_ack();
                    break Ok(());
                }
                WorkerEvent::Done { result, snapshot } => {
                    if let Some(snapshot) = snapshot
                        && let Err(err) = self.project_snapshot(world, snapshot)
                    {
                        break Err(err);
                    }
                    match result {
                        Ok(commit) => commits.push(commit),
                        Err(err) => break Err(map_session_error(err)),
                    }
                }
            }
        };
        record_drain(world, commits, outcome.err())
    }

    /// Store a [`rndr_ui::controls::HostIntent::Command`] token for the button
    /// at `key`.
    ///
    /// Clicks are routed by the button entity. This token is a compatibility
    /// shim for hosts that still read `host_intent`.
    #[deprecated(
        note = "button clicks route by entity through EventRoute; HostIntent::Command tokens are a compatibility shim until built-in buttons migrate"
    )]
    pub fn set_command(&mut self, key: &str, token: u64) {
        self.projection.preset_command(key, token);
    }

    fn deny_job(&self, id: &str) -> Option<(String, String)> {
        let check = self.before_job.as_ref()?;
        let action = self
            .actions()
            .iter()
            .find(|action| action.id == id)?
            .clone();
        match check(&action) {
            Ok(()) => None,
            Err(message) => Some((action.target, message)),
        }
    }

    fn collect_jobs(&mut self, world: &mut World) -> Vec<(String, Option<JsonValue>)> {
        let routed = self.registry.drain_events(world);
        let mut changes = Vec::new();
        let mut clicks = Vec::new();
        for event in routed {
            if event.event == "click" {
                clicks.push(event);
            } else {
                changes.push(event);
            }
        }
        let mut jobs = Vec::new();
        let mut claimed_clicks = HashMap::<Entity, ()>::new();
        for event in changes.into_iter().chain(clicks) {
            if let Some(id) = self.projection.action_for(event.entity, event.event) {
                if event.event == "click" {
                    claimed_clicks.insert(event.entity, ());
                }
                jobs.push((id, payload_json(&event)));
            }
        }
        let owned: HashMap<Entity, ()> = self
            .projection
            .entities
            .values()
            .map(|&entity| (entity, ()))
            .collect();
        let requests = take_action_intents_matching(world, |w, intent| {
            owned.contains_key(&intent.entity) && host_intent(w, intent).is_some()
        });
        for request in &requests {
            if claimed_clicks.contains_key(&request.entity) {
                continue;
            }
            // Deprecated shim: a command token no entity route claimed.
            if let Some(id) = project::resolve_command(world, &self.projection, request) {
                jobs.push((id, None));
            }
        }
        jobs
    }

    /// Run queued and in-flight invokes to completion, acknowledging task
    /// steps immediately. This is the synchronous [`Self::invoke_action`] path.
    fn finish_queued(&mut self, world: &mut World) -> Result<Vec<StoreCommit>, GraphemeUiError> {
        self.bridge.ensure_checked_in()?;
        self.bridge.ack_now();
        let mut commits = Vec::new();
        loop {
            self.bridge.dispatch()?;
            if !self.bridge.has_work() {
                break;
            }
            match self.bridge.recv_worker_event()? {
                WorkerEvent::Step(snapshot) => {
                    self.project_snapshot(world, snapshot)?;
                    self.bridge.release_worker();
                }
                WorkerEvent::Done { result, snapshot } => {
                    if let Some(snapshot) = snapshot {
                        self.project_snapshot(world, snapshot)?;
                    }
                    match result {
                        Ok(commit) => commits.push(commit),
                        Err(err) => return Err(map_session_error(err)),
                    }
                }
            }
        }
        Ok(commits)
    }

    /// Current action list from the last snapshot.
    pub fn actions(&self) -> &[ViewAction] {
        self.last
            .as_ref()
            .map(|s| s.actions.as_slice())
            .unwrap_or(&[])
    }

    /// Evaluated View IR root from the last snapshot.
    ///
    /// The session does not build this JSON while projecting. The first call
    /// exports the typed tree and keeps that document until the next projection.
    pub fn ir_root(&mut self) -> Option<&JsonValue> {
        if self.ir_export.is_none() {
            let snap = self.last.as_ref()?;
            let doc = if snap.tree.is_evaluated() {
                snap.ir_json()
            } else if snap.ir.is_null() {
                return None;
            } else {
                snap.ir.clone()
            };
            self.ir_export = doc.get("root").cloned();
        }
        self.ir_export.as_ref()
    }

    fn project_snapshot(
        &mut self,
        world: &mut World,
        snapshot: AppSnapshot,
    ) -> Result<(), GraphemeUiError> {
        self.ir_export = None;
        if !snapshot.tree.is_evaluated() {
            return Err(GraphemeUiError::Unsupported(
                "app snapshot tree was not evaluated".into(),
            ));
        }
        if let Some(gate) = self.gate.clone() {
            let eval_time = self.bridge.last_eval_time();
            if let Err(diagnostic) = gate(&snapshot, eval_time) {
                // Keep the last accepted tree. On the first eval there is no
                // tree yet, so the overlay is the only thing under the root.
                self.show_overlay(world, &diagnostic);
                return Ok(());
            }
            self.clear_overlay(world);
        }
        project::project_tree(
            world,
            self.root,
            &snapshot.tree,
            &snapshot.actions,
            &mut self.projection,
            &self.registry,
        )?;
        self.last = Some(snapshot);
        Ok(())
    }
}

/// Install [`rndr_ui::UiPlugin`] on an [`rndr_core::App`] (idempotent).
pub fn install(app: &mut rndr_core::App) {
    project::ensure_ui_plugin(app);
    crate::style::install(app);
}

/// Outcome of the latest [`GraphemeSurface::drain_actions`] call.
///
/// Hosts read this after Update. [`drain_installed`] writes it so a failed
/// drain is visible without parsing stderr.
#[derive(Clone, Debug, Default)]
pub struct DrainStatus {
    /// Commits applied by that drain, in order. Each one was synced.
    pub commits: Vec<StoreCommit>,
    /// Set when a queued action failed after the commits above were synced.
    pub error: Option<String>,
}

/// One driven surface, stored as a UI-thread local so an Update system can
/// take it out, drain intents, and put it back.
///
/// One surface per world. [`GraphemeSurface::drive`] refuses a second one.
struct InstalledSurface(Option<GraphemeSurface>);

/// Puts a taken surface back, including when the caller panics.
struct RestoreDriven<'a> {
    world: &'a mut World,
    surface: Option<GraphemeSurface>,
}

impl Drop for RestoreDriven<'_> {
    fn drop(&mut self) {
        if let Some(surface) = self.surface.take() {
            restore_driven(self.world, surface);
        }
    }
}

impl GraphemeSurface {
    /// Park this surface on `app` and drain its actions on every Update,
    /// after rndr has turned a pointer or keyboard activation into a host intent.
    ///
    /// One surface per world. A second call returns [`GraphemeUiError::Usage`]
    /// and drops the surface passed in; the one already parked stays.
    ///
    /// # Errors
    ///
    /// [`GraphemeUiError::Usage`] when a surface is already parked on `app`.
    pub fn drive(self, app: &mut App) -> Result<(), GraphemeUiError> {
        if app.world().has_local::<InstalledSurface>() {
            return Err(GraphemeUiError::Usage(
                "one GraphemeSurface per world; a surface is already parked".into(),
            ));
        }
        self.set_wake(rndr_core::frame_wake(app.world()));
        app.world_mut().insert_local(InstalledSurface(Some(self)));
        app.world_mut().insert_resource(DrainStatus::default());
        app.add_system(Schedule::Update, drain_installed);
        Ok(())
    }
}

/// Update system installed by [`GraphemeSurface::drive`].
///
/// No-op when the surface is not parked. A failure is stored on
/// [`DrainStatus`] and printed. The surface stays parked either way.
pub fn drain_installed(world: &mut World) {
    let Some(surface) = take_driven(world) else {
        return;
    };
    let mut guard = RestoreDriven {
        world,
        surface: Some(surface),
    };
    let RestoreDriven { world, surface } = &mut guard;
    let surface = surface.as_mut().expect("driven surface");
    if let Err(err) = surface.drain_actions(world) {
        eprintln!("grapheme-ui: {err}");
    }
}

/// Run `f` with the surface parked by [`GraphemeSurface::drive`].
///
/// The surface is not in the world for the duration of `f`, so `f` may
/// borrow `world` exclusively. A drop guard puts the surface back if `f`
/// panics. Do not call [`GraphemeSurface::drive`] or [`drain_installed`]
/// from `f`.
pub fn with_driven_surface<R>(
    world: &mut World,
    f: impl FnOnce(&mut GraphemeSurface, &mut World) -> R,
) -> Result<R, GraphemeUiError> {
    let surface = take_driven(world).ok_or_else(|| {
        GraphemeUiError::Usage(
            "no driven GraphemeSurface; call GraphemeSurface::drive first".into(),
        )
    })?;
    let mut guard = RestoreDriven {
        world,
        surface: Some(surface),
    };
    let result = {
        let RestoreDriven { world, surface } = &mut guard;
        f(surface.as_mut().expect("driven surface"), world)
    };
    Ok(result)
}

fn take_driven(world: &mut World) -> Option<GraphemeSurface> {
    world
        .local_mut::<InstalledSurface>()
        .and_then(|slot| slot.0.take())
}

fn restore_driven(world: &mut World, surface: GraphemeSurface) {
    match world.local_mut::<InstalledSurface>() {
        Some(slot) => slot.0 = Some(surface),
        None => world.insert_local(InstalledSurface(Some(surface))),
    }
}

fn payload_json(event: &RoutedEvent) -> Option<JsonValue> {
    if event.payload.is_empty() {
        return None;
    }
    let mut map = JsonMap::new();
    for field in &event.payload {
        let value = match &field.value {
            PayloadValue::String(value) => JsonValue::String(value.clone()),
            PayloadValue::Int(value) => JsonValue::from(*value),
            PayloadValue::Float(value) => JsonValue::from(*value),
            PayloadValue::Bool(value) => JsonValue::from(*value),
        };
        map.insert(field.name.to_string(), value);
    }
    Some(JsonValue::Object(map))
}

fn diagnostic_from_sdk(err: &GraphemeSdkError, path: Option<&Path>) -> Diagnostic {
    let span = err.diagnostics().into_iter().find_map(|diag| diag.span);
    Diagnostic {
        message: registry::clarify_catalog_diagnostic(&err.to_string()),
        file: path.map(|path| path.display().to_string()),
        line: span.as_ref().map(|span| span.line),
        column: span.map(|span| span.column),
    }
}

fn map_session_error(err: grapheme_sdk::GraphemeSdkError) -> GraphemeUiError {
    let msg = err.to_string();
    if msg.contains("stale_action") {
        GraphemeUiError::StaleAction(msg)
    } else {
        GraphemeUiError::Session(err)
    }
}

fn record_drain(
    world: &mut World,
    commits: Vec<StoreCommit>,
    error: Option<GraphemeUiError>,
) -> Result<Vec<StoreCommit>, GraphemeUiError> {
    world.insert_resource(DrainStatus {
        commits: commits.clone(),
        error: error.as_ref().map(ToString::to_string),
    });
    match error {
        Some(err) => Err(err),
        None => Ok(commits),
    }
}
