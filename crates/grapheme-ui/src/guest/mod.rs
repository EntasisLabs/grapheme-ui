//! Mount an untrusted Grapheme program under a host-owned entity.
//!
//! The rndr app owns the window and the parent entity. [`mount_guest`] puts an
//! interpreted guest under that entity. The guest does not rewrite parent
//! history and does not touch host I/O. grapheme-ui does not talk to an agent;
//! it returns [`GuestDiagnostic`] values and the host decides how to show them.
//!
//! The program arrives at runtime, so it runs on grapheme's store-session
//! interpreter. This module does not AOT-compile a guest.
//!
//! # Checks
//!
//! Before the first snapshot is shown:
//!
//! 1. The host catalog is intersected with [`GuestManifest::components`] and
//!    the program is compiled against that document.
//! 2. Every exposed op, every bound event target, and every op those call must
//!    be in [`GuestManifest::ops`]. Every store field a view or function reads
//!    or writes must be granted by [`GuestManifest::data`]. A write grant also
//!    allows the read. A literal tree that is already over `max_nodes` fails
//!    here too.
//! 3. Those rejections are compile errors with a `help:` line. Nothing is mounted.
//!
//! After mount, a capability the manifest did not grant (`http`, `tcp`, …) or a
//! write to a field the write grant does not name fails that invoke, leaves the
//! last good tree up, and returns [`GuestSeverity::Refuse`]. `core` helpers and
//! store `apply` are not capabilities. The default capability grant is empty.
//!
//! Budgets are checked on the guest path only. [`fuel`] installs `eval_time` as
//! the interpreter deadline and a step cap ([`Budgets::max_steps`], or
//! [`DEFAULT_MAX_STEPS`] when that is unset) on the session before each
//! eval. A loop, call, or recursive entry that would pass the cap stops the
//! eval with [`GuestCode::Budget`]. The source line and column come from the
//! fuel span. That eval is discarded, the last good tree stays, and the miss
//! is a nudge ([`GuestSeverity::Nudge`]). On wasm the deadline is not enforced;
//! the step cap still is. A normal surface does not set fuel.
//!
//! Node count, intern bytes, and revisions are still checked after the eval
//! returns, and so is a zero `eval_time` on a view that charged no step. A miss
//! is the same nudge: that snapshot is not projected and the last good tree
//! stays. The first eval has no tree yet, so the mount shows only the error
//! overlay. Later misses do not escalate. A reload whose first eval misses a
//! budget, including fuel, restores the previous program and tree.
//!
//! # Open questions
//!
//! * **Derived edges.** The compiler records a field's state machine and the
//!   runtime rejects an edge that is not in it (`invalid_transition`, reported
//!   as [`GuestCode::WrongState`]). It does not record "this op is legal only
//!   from state S". [`DerivedEdges`] is the extension point. No syntax was added.
//! * **Several guests.** [`GuestHandle::drive`] parks any number of guests and
//!   drains each on Update. [`crate::GraphemeSurface::drive`] is still one
//!   surface per world, in its own slot. TODO: one drive list. Guest drain
//!   also applies budgets, the action log, and derived edges, and
//!   `with_driven_surface` takes the plain surface out of its slot, so folding
//!   the two lists is a trait-object change rather than a rename. Left separate.
//! * **Theme.** Guests resolve style roles through the host `UiTheme`.
//!   [`ThemeGrant::Set`] is refused: no current Grapheme syntax writes that
//!   resource, and this crate will not invent a side channel.
//! * **Intern bytes.** When set, the budget is the summed length of realized
//!   keys, roles, element names, and string props. It is not the session intern
//!   pool, which does not expose a size. Unset skips the walk.
//! * **Revisions per second.** When set, each guest eval counts, including ones
//!   that were discarded. Over the limit, that snapshot is not projected.

mod check;
mod fuel;

pub use fuel::DEFAULT_MAX_STEPS;

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use grapheme_runtime::{AppSnapshot, StoreCommit, ViewAction};
use grapheme_sdk::GraphemeEngine;
use serde::Serialize;
use serde_json::{Map as JsonMap, Value as JsonValue};

use crate::engine::SurfaceBuilder;
use crate::load::Diagnostic;
use crate::surface::{BeforeJob, GraphemeSurface};
use crate::{DrainStatus, ERROR_OVERLAY_KEY, GraphemeUiError, ProjectedNode};

pub use check::COMPONENT_GROUPS;

/// Names the manifest allows. [`AllowList::All`] is the host side's full set:
/// every registered element, every op the program exposes or binds, or every
/// store field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AllowList<T> {
    /// No extra restriction.
    All,
    /// Only these names. Component lists may also name a [`COMPONENT_GROUPS`] entry.
    Only(Vec<T>),
}

impl<T> AllowList<T> {
    /// An allow-list of exactly `items`.
    pub fn only(items: impl IntoIterator<Item = T>) -> Self {
        Self::Only(items.into_iter().collect())
    }
}

/// Fields a guest may read and fields it may write.
///
/// A path is `Store.field`, `Store.*`, or a bare `field` (every store that has
/// that field). A write grant also allows the read. Derived fields are inlined
/// by the compiler, so a view that mentions one is checked as the fields that
/// derive reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataGrant {
    /// Fields the program may read.
    pub read: AllowList<String>,
    /// Fields the program may write.
    pub write: AllowList<String>,
}

impl DataGrant {
    /// Every field of every store, for read and write.
    pub fn all() -> Self {
        Self {
            read: AllowList::All,
            write: AllowList::All,
        }
    }
}

/// Host I/O modules the guest may call. Store `apply` and `core` helpers are
/// not in this list; they are not capabilities.
///
/// The default is [`CapabilityGrant::None`]. An empty [`CapabilityGrant::Only`]
/// is the same denial. Names are module ids (`http`, `tcp`, `smtp`, `email`,
/// `sql`, `surreal`, `secrets`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapabilityGrant {
    /// No host I/O module.
    None,
    /// These module ids only.
    Only(Vec<String>),
}

/// How the guest may use the host theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeGrant {
    /// No theme access. A `style` block is a compile error until
    /// [`GuestManifest::grant_theme_roles`].
    None,
    /// Resolve `style` roles (`bg`, `text`, `accent`, …) through the host
    /// `UiTheme`. The guest never replaces that resource.
    Roles,
    /// Reserved. Mount fails: no Grapheme syntax sets `UiTheme`, and this crate
    /// does not invent one.
    Set,
}

/// Limits for one guest eval. A miss nudges and does not hard-refuse.
///
/// `eval_time` is the interpreter deadline. `max_steps` is the step cap (a
/// loop iteration, a call, or a recursive entry). `None` uses
/// [`DEFAULT_MAX_STEPS`], not an unlimited eval, so a runaway loop still
/// stops on wasm where the deadline is not enforced. The default is one second,
/// that step cap, 10_000 realized nodes, and no intern or revision cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budgets {
    /// Wall-clock deadline of one interpreter eval.
    ///
    /// Mapped to the session fuel timeout. [`Duration::ZERO`] stops at the
    /// first charged boundary, and a view that charges nothing still misses
    /// the post-eval check.
    pub eval_time: Duration,
    /// Realized [`grapheme_runtime::EvalTree`] node count, checked after the eval.
    pub max_nodes: usize,
    /// Optional estimate of realized string bytes. See the module docs.
    pub intern_bytes: Option<usize>,
    /// Optional cap on guest evals in the last second, including discarded ones.
    pub revisions_per_second: Option<u32>,
    /// Charged loop, call, and recursion boundaries allowed in one eval.
    ///
    /// `None` installs [`DEFAULT_MAX_STEPS`]. `Some(0)` stops at the
    /// first charged boundary. The runtime's own call-depth backstop is 16;
    /// a cap below that is what reports deep recursion as fuel rather than as
    /// a call-depth error.
    pub max_steps: Option<u64>,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            eval_time: Duration::from_secs(1),
            max_nodes: 10_000,
            intern_bytes: None,
            revisions_per_second: None,
            max_steps: None,
        }
    }
}

/// What a guest program is allowed to compile and run.
///
/// [`GuestManifest::default`] is [`GuestManifest::locked`] (also
/// [`GuestManifest::deny_all`]): no components, ops, fields, capabilities, or
/// theme until a `grant_*` helper says so. Use it for an agent-written script
/// embedded in a third-party app.
///
/// [`GuestManifest::standalone`] is the preset for the standalone shell: the
/// host catalog, every op the program exposes or binds, every store field, and
/// host theme roles. It allows no host I/O and uses [`Budgets::default`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestManifest {
    /// Elements the script may name. [`AllowList::All`] is the host catalog.
    /// [`AllowList::Only`] entries are element names or [`COMPONENT_GROUPS`] keys.
    pub components: AllowList<String>,
    /// Mutations, tasks, and queries the script may expose, bind, or call from those.
    pub ops: AllowList<String>,
    /// Store fields the script may read or write.
    pub data: DataGrant,
    /// Host I/O modules. Default: none.
    pub capabilities: CapabilityGrant,
    /// Eval limits. A miss nudges.
    pub budgets: Budgets,
    /// Theme access. Default: [`ThemeGrant::Roles`].
    pub theme: ThemeGrant,
}

impl Default for GuestManifest {
    /// [`GuestManifest::locked`].
    fn default() -> Self {
        Self::locked()
    }
}

impl GuestManifest {
    /// Preset for the standalone shell, which runs the user's own file.
    ///
    /// The host catalog, every op, every store field for read and write, and
    /// host theme roles. No host I/O, so no network. [`Budgets::default`].
    pub fn standalone() -> Self {
        Self {
            components: AllowList::All,
            ops: AllowList::All,
            data: DataGrant::all(),
            capabilities: CapabilityGrant::None,
            budgets: Budgets::default(),
            theme: ThemeGrant::Roles,
        }
    }

    /// Deny-by-default manifest for an agent-written script in a third-party app.
    ///
    /// No components, ops, fields, capabilities, or theme until [`Self::grant_components`],
    /// [`Self::grant_ops`], [`Self::grant_read`], [`Self::grant_write`],
    /// [`Self::grant_capabilities`], or [`Self::grant_theme_roles`].
    /// [`Self::default`] is this preset; [`Self::standalone`] is the shell's.
    pub fn locked() -> Self {
        Self {
            components: AllowList::Only(Vec::new()),
            ops: AllowList::Only(Vec::new()),
            data: DataGrant {
                read: AllowList::Only(Vec::new()),
                write: AllowList::Only(Vec::new()),
            },
            capabilities: CapabilityGrant::None,
            budgets: Budgets::default(),
            theme: ThemeGrant::None,
        }
    }

    /// Alias of [`Self::locked`].
    pub fn deny_all() -> Self {
        Self::locked()
    }

    /// Allow these elements or [`COMPONENT_GROUPS`] names.
    ///
    /// A list that is already [`AllowList::All`] stays all.
    pub fn grant_components(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        extend_allow(&mut self.components, names);
        self
    }

    /// Allow these mutations, tasks, and queries.
    pub fn grant_ops(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        extend_allow(&mut self.ops, names);
        self
    }

    /// Allow reads of these `Store.field` paths.
    pub fn grant_read(mut self, fields: impl IntoIterator<Item = impl Into<String>>) -> Self {
        extend_allow(&mut self.data.read, fields);
        self
    }

    /// Allow writes of these `Store.field` paths. A write grant also allows the read.
    pub fn grant_write(mut self, fields: impl IntoIterator<Item = impl Into<String>>) -> Self {
        extend_allow(&mut self.data.write, fields);
        self
    }

    /// Allow these host I/O module ids (`http`, `tcp`, …).
    pub fn grant_capabilities(
        mut self,
        modules: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let names: Vec<String> = modules.into_iter().map(Into::into).collect();
        match &mut self.capabilities {
            CapabilityGrant::None => {
                self.capabilities = CapabilityGrant::Only(names);
            }
            CapabilityGrant::Only(have) => {
                for name in names {
                    if !have.iter().any(|existing| existing == &name) {
                        have.push(name);
                    }
                }
            }
        }
        self
    }

    /// Let the guest resolve style roles through the host `UiTheme`.
    ///
    /// This does not grant replacing `UiTheme`. [`ThemeGrant::Set`] stays refused.
    pub fn grant_theme_roles(mut self) -> Self {
        if self.theme == ThemeGrant::None {
            self.theme = ThemeGrant::Roles;
        }
        self
    }

    /// Replace the eval budgets.
    pub fn with_budgets(mut self, budgets: Budgets) -> Self {
        self.budgets = budgets;
        self
    }
}

fn extend_allow(list: &mut AllowList<String>, names: impl IntoIterator<Item = impl Into<String>>) {
    let AllowList::Only(items) = list else {
        return;
    };
    for name in names {
        let name = name.into();
        if !items.iter().any(|existing| existing == &name) {
            items.push(name);
        }
    }
}

/// Why a guest diagnostic was produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestCode {
    /// The source is not Grapheme.
    Parse,
    /// The source type-checks nowhere, or the compiler rejected it.
    Type,
    /// An element is outside the manifest's component list.
    Component,
    /// An exposed, bound, or called op is outside the manifest's op list.
    Op,
    /// A store field is outside the data grant.
    Field,
    /// An eval exceeded a budget. The last good tree stays.
    Budget,
    /// A host I/O module was not granted. This invoke is refused.
    Capability,
    /// The action id is from an older tree.
    StaleAction,
    /// A lifecycle edge is not in the field's state machine, or a
    /// [`DerivedEdges`] check refused the op.
    WrongState,
    /// The manifest asked to set `UiTheme`, which is not granted.
    Theme,
    /// The manifest or the call was not usable.
    Usage,
}

/// Whether the host should treat this as a fix-and-resubmit nudge or a refused invoke.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestSeverity {
    /// Compile error, stale action, wrong state, or budget miss.
    /// The last good tree stays. A budget miss does not escalate when it repeats.
    Nudge,
    /// Capability or ungranted write. This invoke did not run.
    Refuse,
}

/// One structured diagnostic a host can forward to the agent that wrote the script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuestDiagnostic {
    /// Path the host loaded, when there was one.
    pub file: Option<String>,
    /// 1-based line, when the failure has a position.
    pub line: Option<u32>,
    /// 1-based column, when the failure has a position.
    pub column: Option<u32>,
    /// Machine-readable kind.
    pub code: GuestCode,
    /// Nudge or hard refusal.
    pub severity: GuestSeverity,
    /// What failed.
    pub message: String,
    /// What the agent can change. Shown after `help:` in [`Display`](std::fmt::Display).
    pub help: Option<String>,
}

impl std::fmt::Display for GuestDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.file, self.line, self.column) {
            (Some(file), Some(line), Some(column)) => {
                write!(f, "{file}:{line}:{column}: {}", self.message)?;
            }
            (Some(file), Some(line), None) => {
                write!(f, "{file}:{line}: {}", self.message)?;
            }
            (None, Some(line), Some(column)) => {
                write!(f, "{line}:{column}: {}", self.message)?;
            }
            _ => write!(f, "{}", self.message)?,
        }
        if let Some(help) = &self.help {
            write!(f, "\nhelp: {help}")?;
        }
        Ok(())
    }
}

/// Compile or mount failure. The diagnostics are the value a host forwards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestError {
    /// One or more diagnostics. Empty only if a caller builds it that way.
    pub diagnostics: Vec<GuestDiagnostic>,
}

impl GuestError {
    fn one(diagnostic: GuestDiagnostic) -> Self {
        Self {
            diagnostics: vec![diagnostic],
        }
    }
}

impl std::fmt::Display for GuestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{diagnostic}")?;
        }
        Ok(())
    }
}

impl std::error::Error for GuestError {}

/// One action the guest ran, for the host and the agent that wrote the script.
///
/// `args` are the action's bound arguments plus the event payload, when this
/// invoke had one. `from_state` and `to_state` are the store object around the
/// commit when the session can snapshot it. Replay and undo are out of scope.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ActionRecord {
    /// Mutation or task name (`SetOn`, not the opaque action id).
    pub action: String,
    /// Bound arguments and the event payload.
    pub args: JsonValue,
    /// Store fields before the commit.
    pub from_state: Option<JsonValue>,
    /// Store fields after the commit.
    pub to_state: Option<JsonValue>,
}

/// Result of [`GuestHandle::reload`].
///
/// `applied` means the new snapshot was projected. A compile or manifest
/// failure does not load the program. A budget miss on the new program's first
/// eval rolls the session back to the previous program and tree
/// (`applied` is false, `rolled_back` is true).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReloadReport {
    /// The new tree is what the world is showing.
    pub applied: bool,
    /// The new program was loaded and then restored, because its first eval missed a budget.
    pub rolled_back: bool,
    /// Empty when the reload projected. Otherwise the value to forward.
    pub diagnostics: Vec<GuestDiagnostic>,
}

/// Ops that are legal only from a proven lifecycle state.
///
/// The pinned compiler does not attach that fact to an op. [`AllowDerivedEdges`]
/// allows every op the manifest already accepted. A host can replace it with
/// [`GuestHandle::set_derived_edges`]. A refusal is [`GuestCode::WrongState`]
/// and does not run the invoke. This is not a syntax change.
pub trait DerivedEdges: Send + Sync {
    /// `Ok` lets `op` run against `state`. `Err` is the diagnostic message.
    fn allow(&self, op: &str, state: &JsonValue) -> Result<(), String>;
}

/// The default derived-edge check: every manifest-allowed op may run.
#[derive(Clone, Copy, Debug, Default)]
pub struct AllowDerivedEdges;

impl DerivedEdges for AllowDerivedEdges {
    fn allow(&self, _op: &str, _state: &JsonValue) -> Result<(), String> {
        Ok(())
    }
}

struct Live {
    budgets: Mutex<Budgets>,
    revisions: Mutex<VecDeque<Instant>>,
    notes: Mutex<Vec<GuestDiagnostic>>,
    had_tree: AtomicBool,
    edges: Mutex<Arc<dyn DerivedEdges>>,
    edge_state: Mutex<JsonValue>,
    stores: Vec<(String, Vec<String>)>,
    write: AllowList<String>,
    capabilities: CapabilityGrant,
    file: Option<String>,
}

/// A guest program mounted under a host entity.
///
/// Dropping the handle drops the session thread. It does not despawn the
/// projected entities; that matches [`GraphemeSurface`].
pub struct GuestHandle {
    surface: GraphemeSurface,
    live: Arc<Live>,
    manifest: GuestManifest,
    log: Vec<ActionRecord>,
    last_notes: Vec<GuestDiagnostic>,
    file: Option<String>,
    allowed: Vec<String>,
    /// Last program whose eval was accepted, or the program from mount when
    /// the first eval missed and there was nothing to restore.
    program: grapheme_artifact::ArtifactEnvelope,
    /// [`Self::set_derived_edges`] installed a check that needs live state.
    custom_edges: bool,
}

impl std::fmt::Debug for GuestHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuestHandle")
            .field("glyph", &self.glyph())
            .field("root", &self.root())
            .finish_non_exhaustive()
    }
}

/// Compile `source` against the manifest and mount it under `parent`.
///
/// `source` is interpreted. Call [`crate::install`] before this so widgets
/// exist. `glyph` selects a UI glyph; `None` is the only glyph in the file.
///
/// The default builder is the host catalog (built-ins plus `rndr_view`). Pass
/// a [`SurfaceBuilder`] to [`mount_guest_with`] to register adapters or a policy.
pub fn mount_guest(
    world: &mut rndr_core::World,
    parent: rndr_core::Entity,
    source: &str,
    manifest: &GuestManifest,
    glyph: Option<&str>,
) -> Result<GuestHandle, GuestError> {
    mount_guest_with(
        SurfaceBuilder::new(),
        world,
        parent,
        source,
        None,
        manifest,
        glyph,
    )
}

/// [`mount_guest`] with a host [`SurfaceBuilder`].
///
/// `file` is recorded on diagnostics and is not read.
pub fn mount_guest_with(
    builder: SurfaceBuilder,
    world: &mut rndr_core::World,
    parent: rndr_core::Entity,
    source: &str,
    file: Option<&Path>,
    manifest: &GuestManifest,
    glyph: Option<&str>,
) -> Result<GuestHandle, GuestError> {
    mount_with(builder, world, parent, source, file, manifest, glyph)
}

/// Read `path` and mount it. The path is the diagnostic file name.
pub fn mount_guest_path(
    world: &mut rndr_core::World,
    parent: rndr_core::Entity,
    path: &Path,
    manifest: &GuestManifest,
    glyph: Option<&str>,
) -> Result<GuestHandle, GuestError> {
    let source = fs::read_to_string(path).map_err(|err| {
        GuestError::one(check::diag(
            GuestCode::Usage,
            GuestSeverity::Nudge,
            format!("failed to read {}: {err}", path.display()),
            None,
            Some(&path.display().to_string()),
            None,
        ))
    })?;
    mount_guest_with(
        SurfaceBuilder::new(),
        world,
        parent,
        &source,
        Some(path),
        manifest,
        glyph,
    )
}

/// Mount UTF-8 `bytes`. Invalid UTF-8 is a usage diagnostic.
pub fn mount_guest_bytes(
    world: &mut rndr_core::World,
    parent: rndr_core::Entity,
    bytes: &[u8],
    file: Option<&Path>,
    manifest: &GuestManifest,
    glyph: Option<&str>,
) -> Result<GuestHandle, GuestError> {
    let source = std::str::from_utf8(bytes).map_err(|err| {
        GuestError::one(check::diag(
            GuestCode::Usage,
            GuestSeverity::Nudge,
            format!("guest source is not utf-8: {err}"),
            None,
            file.map(|path| path.display().to_string()).as_deref(),
            None,
        ))
    })?;
    mount_guest_with(
        SurfaceBuilder::new(),
        world,
        parent,
        source,
        file,
        manifest,
        glyph,
    )
}

fn mount_with(
    builder: SurfaceBuilder,
    world: &mut rndr_core::World,
    parent: rndr_core::Entity,
    source: &str,
    file: Option<&Path>,
    manifest: &GuestManifest,
    glyph: Option<&str>,
) -> Result<GuestHandle, GuestError> {
    if matches!(manifest.theme, ThemeGrant::Set) {
        return Err(GuestError::one(check::diag(
            GuestCode::Theme,
            GuestSeverity::Refuse,
            "theme grant Set is refused: no Grapheme syntax sets UiTheme",
            Some(
                "guests consume the host theme through style roles (ThemeGrant::Roles). this crate does not invent a way to replace UiTheme"
                    .into(),
            ),
            file.map(|path| path.display().to_string()).as_deref(),
            None,
        )));
    }
    let file_owned = file.map(|path| path.display().to_string());
    let file_ref = file_owned.as_deref();
    let host_names: Vec<String> = builder
        .adapters()
        .iter()
        .map(|adapter| adapter.catalog.name.clone())
        .collect();
    let allowed =
        check::resolve_components(&manifest.components, &host_names).map_err(GuestError::one)?;
    let keep: HashSet<String> = allowed.iter().cloned().collect();
    let builder = builder.retain_adapters(&keep).time_evals();
    let catalog = builder.catalog_document();
    let engine = GraphemeEngine::builder()
        .element_catalog(&catalog)
        .map_err(|err| GuestError {
            diagnostics: check::from_sdk(&err, file_ref, &allowed),
        })?
        .build();
    let artifact = engine.compile_artifact(source).map_err(|err| GuestError {
        diagnostics: check::from_sdk(&err, file_ref, &allowed),
    })?;
    let static_diags = check::check_program(source, file_ref, &artifact, manifest, &allowed);
    if !static_diags.is_empty() {
        return Err(GuestError {
            diagnostics: static_diags,
        });
    }
    let program = artifact.clone();
    let stores = artifact
        .payload
        .mir
        .stores
        .iter()
        .map(|store| {
            (
                store.name.clone(),
                store
                    .fields
                    .iter()
                    .map(|field| field.name.clone())
                    .collect(),
            )
        })
        .collect();
    let live = Arc::new(Live {
        budgets: Mutex::new(manifest.budgets),
        revisions: Mutex::new(VecDeque::new()),
        notes: Mutex::new(Vec::new()),
        had_tree: AtomicBool::new(false),
        edges: Mutex::new(Arc::new(AllowDerivedEdges)),
        edge_state: Mutex::new(JsonValue::Null),
        stores,
        write: manifest.data.write.clone(),
        capabilities: manifest.capabilities.clone(),
        file: file_owned.clone(),
    });
    let admit = Arc::clone(&live);
    let gate = Arc::clone(&live);
    let builder = builder
        .chain_interceptor(move |call| {
            check::admit_call(
                call,
                &admit.capabilities,
                &admit.write,
                &admit.stores,
                admit.file.as_deref(),
            )
            .map(|diagnostic| {
                let message = diagnostic.message.clone();
                lock(&admit.notes).push(diagnostic);
                Err(crate::HostCallError::Fatal(message))
            })
        })
        .snapshot_gate(Arc::new(move |snapshot, eval_time| {
            budget_gate(&gate, snapshot, eval_time)
        }))
        .with_fuel(fuel::fuel_budget(&manifest.budgets));
    let mut surface = builder
        .mount(world, parent, source, glyph)
        .map_err(|err| GuestError {
            diagnostics: vec![diagnostic_from_ui(&err, file_ref)],
        })?;
    let edge = Arc::clone(&live);
    let check: BeforeJob = Arc::new(move |action: &ViewAction| {
        let state = lock(&edge.edge_state).clone();
        let edges = lock(&edge.edges).clone();
        edges.allow(&action.target, &state)
    });
    surface.set_before_job(Some(check));
    let mut handle = GuestHandle {
        surface,
        live,
        manifest: manifest.clone(),
        log: Vec::new(),
        last_notes: Vec::new(),
        file: file_owned,
        allowed,
        program,
        custom_edges: false,
    };
    handle.absorb_ok();
    Ok(handle)
}

fn budget_gate(live: &Live, snapshot: &AppSnapshot, eval_time: Duration) -> Result<(), Diagnostic> {
    let budgets = *lock(&live.budgets);
    let had_tree = live.had_tree.load(Ordering::Relaxed);
    let mut revisions = lock(&live.revisions);
    let notes = check::assess_budget(
        snapshot,
        eval_time,
        &budgets,
        &mut revisions,
        had_tree,
        live.file.as_deref(),
    );
    drop(revisions);
    if notes.is_empty() {
        live.had_tree.store(true, Ordering::Relaxed);
        Ok(())
    } else {
        let overlay = overlay_of(&notes[0]);
        lock(&live.notes).extend(notes);
        Err(overlay)
    }
}

impl GuestHandle {
    /// Host-owned parent of the guest root. The root itself is [`Self::root`].
    pub fn root(&self) -> rndr_core::Entity {
        self.surface.root()
    }

    /// Mounted UI glyph name.
    pub fn glyph(&self) -> &str {
        self.surface.glyph()
    }

    /// Latest projected snapshot. `None` until an eval is accepted.
    ///
    /// A first-mount budget miss leaves this empty: the world shows the overlay only.
    pub fn snapshot(&self) -> Option<&AppSnapshot> {
        self.surface.snapshot()
    }

    /// Actions in the last accepted snapshot, including `expose:` ids.
    pub fn actions(&self) -> &[ViewAction] {
        self.surface.actions()
    }

    /// Projected nodes, including the error overlay when one is showing.
    pub fn projected_nodes(&self, world: &rndr_core::World) -> Vec<ProjectedNode> {
        self.surface.projected_nodes(world)
    }

    /// Diagnostics from the latest mount, reload, sync, invoke, or drain.
    ///
    /// Empty after an eval that was accepted and an invoke that was not refused.
    pub fn diagnostics(&self) -> &[GuestDiagnostic] {
        &self.last_notes
    }

    /// Actions this guest has committed, oldest first.
    pub fn action_log(&self) -> &[ActionRecord] {
        &self.log
    }

    /// The manifest this guest was mounted with. [`Self::set_budgets`] updates it.
    pub fn manifest(&self) -> &GuestManifest {
        &self.manifest
    }

    /// Replace budgets. The next eval uses `budgets`. The current tree stays.
    pub fn set_budgets(&mut self, budgets: Budgets) {
        *lock(&self.live.budgets) = budgets;
        self.manifest.budgets = budgets;
    }

    /// Replace the derived-edge check. See [`DerivedEdges`].
    ///
    /// The check needs the store state after a running task, so with one
    /// installed a frame that drains during a task waits for the task.
    pub fn set_derived_edges(&mut self, edges: Arc<dyn DerivedEdges>) {
        *lock(&self.live.edges) = edges;
        self.custom_edges = true;
    }

    /// Re-evaluate and project, honoring budgets.
    ///
    /// A budget miss returns `Ok` and leaves [`Self::diagnostics`] set. The
    /// previous tree stays.
    pub fn sync(&mut self, world: &mut rndr_core::World) -> Result<(), GuestError> {
        self.begin();
        self.arm_fuel();
        if let Err(err) = self.surface.ensure_session() {
            return Err(self.absorb(err));
        }
        match self.surface.sync(world) {
            Ok(_) => {
                self.absorb_ok();
                Ok(())
            }
            Err(GraphemeUiError::Usage(message)) if message.contains("not projected") => {
                self.absorb_ok();
                Ok(())
            }
            Err(err) => {
                let error = self.absorb(err);
                if budget_only(&error.diagnostics) {
                    self.show_budget_overlay(world, &error.diagnostics);
                    Ok(())
                } else {
                    Err(error)
                }
            }
        }
    }

    /// Invoke an action id. Same ids as [`GraphemeSurface::invoke_action`](crate::GraphemeSurface::invoke_action).
    ///
    /// A derived-edge refusal does not call the interpreter. A capability
    /// refusal or `invalid_transition` comes back as [`GuestError`] and does
    /// not replace the tree. A fuel stop is a budget nudge too: nothing from
    /// that eval is committed, the last good tree stays, and the session can
    /// run the next invoke. A post-eval budget miss still returns the commit
    /// when the store accepted it, and does not project the new tree.
    pub fn invoke_action(
        &mut self,
        world: &mut rndr_core::World,
        id: &str,
    ) -> Result<StoreCommit, GuestError> {
        let action = self
            .surface
            .actions()
            .iter()
            .find(|action| action.id == id)
            .cloned();
        let store = self.store_name();
        let state = self.store_json(&store);
        if let Some(action) = &action
            && let Err(message) = self.edge_result(&action.target, state.as_ref())
        {
            let diagnostic = wrong_state(&action.target, &message, self.file.as_deref());
            self.last_notes = vec![diagnostic.clone()];
            return Err(GuestError::one(diagnostic));
        }
        self.begin();
        self.arm_fuel();
        let mut state = state;
        let result = self.surface.invoke_action(world, id);
        match result {
            Ok(commit) => {
                let name = action
                    .as_ref()
                    .map(|action| action.target.clone())
                    .or_else(|| {
                        commit
                            .committed
                            .as_ref()
                            .and_then(|rev| rev.cause.name.clone())
                    })
                    .unwrap_or_else(|| id.to_string());
                let args = action
                    .as_ref()
                    .map(|action| args_of(action, None))
                    .unwrap_or(JsonValue::Null);
                self.push_record(name, args, &mut state, &commit);
                self.absorb_ok();
                Ok(commit)
            }
            Err(err) => {
                let error = self.absorb(err);
                if error
                    .diagnostics
                    .iter()
                    .any(|note| note.code == GuestCode::Budget)
                {
                    self.show_budget_overlay(world, &error.diagnostics);
                }
                Err(error)
            }
        }
    }

    /// Drain this guest's widget events, then project.
    ///
    /// Derived-edge refusals skip that action and fail the call after any
    /// earlier commits, which are already on [`Self::action_log`]. Budget
    /// misses stay in [`Self::diagnostics`] and do not fail the call.
    pub fn drain_actions(
        &mut self,
        world: &mut rndr_core::World,
    ) -> Result<Vec<StoreCommit>, GuestError> {
        self.begin();
        // Touching the session while a task runs would check it out and
        // block this frame until the task ends. Fuel armed before the task
        // still applies; with no derived edges to check, the last store
        // state stands in for a fresh read.
        let mut state = if self.surface.has_work() && !self.custom_edges {
            Some(lock(&self.live.edge_state).clone()).filter(|state| !state.is_null())
        } else {
            self.arm_fuel();
            let store = self.store_name();
            self.store_json(&store)
        };
        if let Some(state) = &state {
            *lock(&self.live.edge_state) = state.clone();
        }
        let known = self.surface.actions().to_vec();
        self.surface.set_trace_jobs(true);
        let result = self.surface.drain_actions(world);
        let jobs = self.surface.take_traced_jobs();
        let denials = self.surface.take_job_denials();
        let commits = match &result {
            Ok(commits) => commits.clone(),
            Err(_) => world
                .resource::<DrainStatus>()
                .map(|status| status.commits.clone())
                .unwrap_or_default(),
        };
        for ((id, payload), commit) in jobs.iter().zip(commits.iter()) {
            let known_action = known.iter().find(|action| &action.id == id);
            let name = commit
                .committed
                .as_ref()
                .and_then(|rev| rev.cause.name.clone())
                .or_else(|| known_action.map(|action| action.target.clone()))
                .unwrap_or_else(|| id.clone());
            let args = known_action
                .map(|action| args_of(action, payload.as_ref()))
                .unwrap_or(JsonValue::Null);
            self.push_record(name, args, &mut state, commit);
        }
        if let Some(state) = &state {
            *lock(&self.live.edge_state) = state.clone();
        }
        let mut notes = self.take_notes();
        for (op, message) in &denials {
            notes.push(wrong_state(op, message, self.file.as_deref()));
        }
        self.last_notes = notes.clone();
        if !denials.is_empty() {
            return Err(GuestError { diagnostics: notes });
        }
        match result {
            Ok(commits) => Ok(commits),
            Err(err) => {
                self.explain(&err, &mut notes);
                self.last_notes = notes.clone();
                if budget_only(&notes) {
                    self.show_budget_overlay(world, &notes);
                    Ok(commits)
                } else {
                    Err(GuestError { diagnostics: notes })
                }
            }
        }
    }

    /// Replace the source. A failing compile or manifest check does not unmount
    /// the last good tree and does not load the new program. The returned
    /// diagnostics are what the host forwards.
    pub fn reload(
        &mut self,
        world: &mut rndr_core::World,
        source: &str,
        file: Option<&Path>,
    ) -> ReloadReport {
        let file_owned = file
            .map(|path| path.display().to_string())
            .or_else(|| self.file.clone());
        let file_ref = file_owned.as_deref();
        self.begin();
        if let Some((line, column)) = crate::registry::retired_catalog_in_source(source) {
            let diagnostic = check::diag(
                GuestCode::Type,
                GuestSeverity::Nudge,
                crate::registry::retired_catalog_diagnostic(),
                Some("use catalog grapheme-ui/v2".into()),
                file_ref,
                Some((line, column)),
            );
            self.show(world, &diagnostic);
            return kept(vec![diagnostic]);
        }
        let catalog = self.surface.catalog().to_string();
        let engine = match GraphemeEngine::builder().element_catalog(&catalog) {
            Ok(builder) => builder.build(),
            Err(err) => {
                let diagnostics = check::from_sdk(&err, file_ref, &self.allowed);
                self.show_all(world, &diagnostics);
                return kept(diagnostics);
            }
        };
        let artifact = match engine.compile_artifact(source) {
            Ok(artifact) => artifact,
            Err(err) => {
                let diagnostics = check::from_sdk(&err, file_ref, &self.allowed);
                self.show_all(world, &diagnostics);
                return kept(diagnostics);
            }
        };
        let static_diags =
            check::check_program(source, file_ref, &artifact, &self.manifest, &self.allowed);
        if !static_diags.is_empty() {
            self.show_all(world, &static_diags);
            return kept(static_diags);
        }
        let checkpoint = self.surface.session().checkpoint();
        self.arm_fuel();
        match self.surface.reload_artifact(world, artifact.clone(), None) {
            Ok(()) => {
                let notes = self.take_notes();
                if notes.iter().any(|note| note.code == GuestCode::Budget) {
                    return self.rollback_reload(world, notes, file_ref, &checkpoint);
                }
                self.program = artifact;
                self.last_notes = notes.clone();
                ReloadReport {
                    applied: true,
                    rolled_back: false,
                    diagnostics: notes,
                }
            }
            Err(err) => {
                let mut notes = self.take_notes();
                self.explain(&err, &mut notes);
                if notes.iter().any(|note| note.code == GuestCode::Budget) {
                    return self.rollback_reload(world, notes, file_ref, &checkpoint);
                }
                self.last_notes = notes.clone();
                kept(notes)
            }
        }
    }

    /// Put the previous program back after the new one's first eval missed a budget.
    fn rollback_reload(
        &mut self,
        world: &mut rndr_core::World,
        mut notes: Vec<GuestDiagnostic>,
        file: Option<&str>,
        checkpoint: &grapheme_runtime::StoreCheckpoint,
    ) -> ReloadReport {
        let previous = self.program.clone();
        self.arm_fuel();
        match self
            .surface
            .reload_artifact(world, previous, Some(checkpoint))
        {
            Ok(()) => {
                notes.extend(self.take_notes());
                let why = notes
                    .iter()
                    .filter(|note| note.code == GuestCode::Budget)
                    .map(|note| note.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ");
                notes.push(check::diag(
                    GuestCode::Budget,
                    GuestSeverity::Nudge,
                    format!(
                        "reload rolled back: {why}. the previous program, its tree and its field values are restored"
                    ),
                    Some(
                        "the new program's first eval missed a budget, so the session was put back"
                            .into(),
                    ),
                    file,
                    None,
                ));
                self.last_notes = notes.clone();
                ReloadReport {
                    applied: false,
                    rolled_back: true,
                    diagnostics: notes,
                }
            }
            Err(err) => {
                let error = self.absorb(err);
                notes.extend(error.diagnostics);
                notes.push(check::diag(
                    GuestCode::Usage,
                    GuestSeverity::Nudge,
                    "reload could not restore the previous program after a budget miss",
                    Some(
                        "the new program's first eval missed a budget and rolling it back failed"
                            .into(),
                    ),
                    file,
                    None,
                ));
                self.last_notes = notes.clone();
                ReloadReport {
                    applied: false,
                    rolled_back: false,
                    diagnostics: notes,
                }
            }
        }
    }

    /// [`Self::reload`] reading `path` from disk.
    pub fn reload_path(&mut self, world: &mut rndr_core::World, path: &Path) -> ReloadReport {
        match fs::read_to_string(path) {
            Ok(source) => self.reload(world, &source, Some(path)),
            Err(err) => {
                let diagnostic = check::diag(
                    GuestCode::Usage,
                    GuestSeverity::Nudge,
                    format!("failed to read {}: {err}", path.display()),
                    None,
                    Some(&path.display().to_string()),
                    None,
                );
                self.last_notes = vec![diagnostic.clone()];
                kept(vec![diagnostic])
            }
        }
    }

    /// Park this guest and drain it on every Update, alongside any guests already parked.
    ///
    /// This does not use [`GraphemeSurface::drive`](crate::GraphemeSurface::drive),
    /// which is still one surface per world. Several guests in one app each call this.
    pub fn drive(self, app: &mut rndr_core::App) -> Result<(), GuestError> {
        self.surface.set_wake(rndr_core::frame_wake(app.world()));
        if !app.world().has_local::<ParkedGuests>() {
            app.world_mut().insert_local(ParkedGuests(Vec::new()));
            app.add_system(rndr_core::Schedule::Update, drain_guests);
        }
        app.world_mut()
            .local_mut::<ParkedGuests>()
            .expect("guest list was just inserted")
            .0
            .push(self);
        Ok(())
    }

    fn store_name(&self) -> String {
        self.surface
            .snapshot()
            .map(|snapshot| snapshot.store.clone())
            .unwrap_or_default()
    }

    fn store_json(&mut self, store: &str) -> Option<JsonValue> {
        if store.is_empty() {
            return None;
        }
        self.surface.session().snapshot(store).ok()
    }

    fn edge_result(&self, op: &str, state: Option<&JsonValue>) -> Result<(), String> {
        let edges = lock(&self.live.edges).clone();
        let fallback = JsonValue::Null;
        edges.allow(op, state.unwrap_or(&fallback))
    }

    fn push_record(
        &mut self,
        action: String,
        args: JsonValue,
        state: &mut Option<JsonValue>,
        commit: &StoreCommit,
    ) {
        let (from_state, to_state) = match state {
            Some(current) => {
                let from = current.clone();
                if let Some(revision) = &commit.committed
                    && let Some(object) = current.as_object_mut()
                {
                    for (field, change) in &revision.diff {
                        if let Some(new) = change.as_array().and_then(|pair| pair.get(1)) {
                            object.insert(field.clone(), new.clone());
                        }
                    }
                }
                (Some(from), Some(current.clone()))
            }
            None => (None, None),
        };
        self.log.push(ActionRecord {
            action,
            args,
            from_state,
            to_state,
        });
    }

    fn begin(&self) {
        lock(&self.live.notes).clear();
    }

    fn arm_fuel(&mut self) {
        let budgets = *lock(&self.live.budgets);
        fuel::install_fuel(self.surface.session(), &budgets);
    }

    fn take_notes(&mut self) -> Vec<GuestDiagnostic> {
        std::mem::take(&mut *lock(&self.live.notes))
    }

    fn absorb_ok(&mut self) {
        self.last_notes = self.take_notes();
    }

    fn explain(&self, err: &GraphemeUiError, notes: &mut Vec<GuestDiagnostic>) {
        if let Some(diagnostic) = fuel_diag_from(err, self.file.as_deref()) {
            notes.insert(0, diagnostic);
        } else if notes.is_empty() {
            notes.push(diagnostic_from_ui(err, self.file.as_deref()));
        }
    }

    fn absorb(&mut self, err: GraphemeUiError) -> GuestError {
        let mut notes = self.take_notes();
        self.explain(&err, &mut notes);
        self.last_notes = notes.clone();
        GuestError { diagnostics: notes }
    }

    fn show_budget_overlay(&mut self, world: &mut rndr_core::World, notes: &[GuestDiagnostic]) {
        let Some(first) = notes.iter().find(|note| note.code == GuestCode::Budget) else {
            return;
        };
        self.surface.show_overlay(world, &overlay_of(first));
    }

    fn show(&mut self, world: &mut rndr_core::World, diagnostic: &GuestDiagnostic) {
        self.surface.show_overlay(world, &overlay_of(diagnostic));
        self.last_notes = vec![diagnostic.clone()];
    }

    /// Show every diagnostic of `report` in the error overlay, one per line.
    ///
    /// A clean report leaves the overlay as the reload left it: cleared by an
    /// accepted tree.
    pub(crate) fn show_report(&mut self, world: &mut rndr_core::World, report: &ReloadReport) {
        if report.diagnostics.is_empty() {
            return;
        }
        let message = report
            .diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        self.surface.show_overlay(
            world,
            &Diagnostic {
                message,
                file: None,
                line: None,
                column: None,
            },
        );
    }

    pub(crate) fn surface_mut(&mut self) -> &mut GraphemeSurface {
        &mut self.surface
    }

    fn show_all(&mut self, world: &mut rndr_core::World, diagnostics: &[GuestDiagnostic]) {
        if let Some(first) = diagnostics.first() {
            self.surface.show_overlay(world, &overlay_of(first));
        }
        self.last_notes = diagnostics.to_vec();
    }
}

struct ParkedGuests(Vec<GuestHandle>);

struct RestoreGuests<'a> {
    world: &'a mut rndr_core::World,
    guests: Vec<GuestHandle>,
}

impl Drop for RestoreGuests<'_> {
    fn drop(&mut self) {
        restore_guests(self.world, std::mem::take(&mut self.guests));
    }
}

/// Update system installed by [`GuestHandle::drive`].
///
/// Drains every parked guest. A failure is printed and stored on that guest;
/// the guest stays parked.
pub fn drain_guests(world: &mut rndr_core::World) {
    let Some(guests) = take_guests(world) else {
        return;
    };
    let mut guard = RestoreGuests { world, guests };
    let RestoreGuests { world, guests } = &mut guard;
    for guest in guests.iter_mut() {
        if let Err(err) = guest.drain_actions(world) {
            eprintln!("grapheme-ui guest: {err}");
        }
    }
}

/// Borrow the parked guest whose root is `root`.
///
/// The guest is back in the world when this returns, including when `f` panics.
pub fn with_guest<R>(
    world: &mut rndr_core::World,
    root: rndr_core::Entity,
    f: impl FnOnce(&mut GuestHandle, &mut rndr_core::World) -> R,
) -> Result<R, GuestError> {
    let guests = take_guests(world).ok_or_else(|| {
        GuestError::one(check::diag(
            GuestCode::Usage,
            GuestSeverity::Nudge,
            "no parked guests; call GuestHandle::drive first",
            None,
            None,
            None,
        ))
    })?;
    let mut guard = RestoreGuests { world, guests };
    let pos = guard
        .guests
        .iter()
        .position(|guest| guest.root() == root)
        .ok_or_else(|| {
            GuestError::one(check::diag(
                GuestCode::Usage,
                GuestSeverity::Nudge,
                "no parked guest with that root",
                None,
                None,
                None,
            ))
        })?;
    let RestoreGuests { world, guests } = &mut guard;
    Ok(f(&mut guests[pos], world))
}

fn take_guests(world: &mut rndr_core::World) -> Option<Vec<GuestHandle>> {
    world
        .local_mut::<ParkedGuests>()
        .map(|slot| std::mem::take(&mut slot.0))
}

fn restore_guests(world: &mut rndr_core::World, guests: Vec<GuestHandle>) {
    match world.local_mut::<ParkedGuests>() {
        Some(slot) => slot.0 = guests,
        None => world.insert_local(ParkedGuests(guests)),
    }
}

fn kept(diagnostics: Vec<GuestDiagnostic>) -> ReloadReport {
    ReloadReport {
        applied: false,
        rolled_back: false,
        diagnostics,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

fn overlay_of(diagnostic: &GuestDiagnostic) -> Diagnostic {
    Diagnostic {
        message: diagnostic.to_string(),
        file: diagnostic.file.clone(),
        line: diagnostic.line,
        column: diagnostic.column,
    }
}

fn wrong_state(op: &str, message: &str, file: Option<&str>) -> GuestDiagnostic {
    check::diag(
        GuestCode::WrongState,
        GuestSeverity::Nudge,
        format!("op '{op}' is not valid from the current state: {message}"),
        Some(
            "derived edges are a host check, not Grapheme syntax. the last good tree stays. a lifecycle miss from the runtime uses the same code"
                .into(),
        ),
        file,
        None,
    )
}

fn budget_only(notes: &[GuestDiagnostic]) -> bool {
    !notes.is_empty() && notes.iter().all(|note| note.code == GuestCode::Budget)
}

fn fuel_diag_from(err: &GraphemeUiError, file: Option<&str>) -> Option<GuestDiagnostic> {
    match err {
        GraphemeUiError::Session(sdk) => sdk
            .fuel_exhausted()
            .map(|fuel| check::fuel_diagnostic(fuel, file)),
        _ => None,
    }
}

fn diagnostic_from_ui(err: &GraphemeUiError, file: Option<&str>) -> GuestDiagnostic {
    if let Some(diagnostic) = fuel_diag_from(err, file) {
        return diagnostic;
    }
    let message = err.to_string();
    let (code, severity, help) = if matches!(err, GraphemeUiError::StaleAction(_))
        || message.contains("stale_action")
    {
        (
            GuestCode::StaleAction,
            GuestSeverity::Nudge,
            Some("the action id is from an older tree. read actions() again and resubmit".into()),
        )
    } else if message.contains("invalid_transition") {
        (
            GuestCode::WrongState,
            GuestSeverity::Nudge,
            Some(
                "that lifecycle edge is not in the state machine. nothing was committed and the last good tree stays"
                    .into(),
            ),
        )
    } else if message.contains("capability_denied") || message.contains("write_denied") {
        (
            GuestCode::Capability,
            GuestSeverity::Refuse,
            Some("this invoke is refused and the last good tree stays".into()),
        )
    } else {
        (GuestCode::Usage, GuestSeverity::Nudge, None)
    };
    GuestDiagnostic {
        file: file.map(str::to_string),
        line: None,
        column: None,
        code,
        severity,
        message,
        help,
    }
}

fn args_of(action: &ViewAction, payload: Option<&JsonValue>) -> JsonValue {
    let mut args: JsonMap<String, JsonValue> = action.bound_args.clone();
    if let Some(JsonValue::Object(extra)) = payload {
        for (key, value) in extra {
            args.insert(key.clone(), value.clone());
        }
    }
    JsonValue::Object(args)
}

/// The overlay key, re-exported for guests that want to ignore it when listing program nodes.
pub fn overlay_key() -> &'static str {
    ERROR_OVERLAY_KEY
}
