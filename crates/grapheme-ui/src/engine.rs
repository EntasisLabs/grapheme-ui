//! Engine options a host passes into [`crate::GraphemeSurface::mount`].
//!
//! The hooks are the public [`grapheme_sdk::GraphemeEngine`] builder. This
//! module does not construct a [`grapheme_runtime::StoreSession`] itself.

use std::sync::Arc;
use std::time::Duration;

use grapheme_runtime::AppSnapshot;
pub use grapheme_runtime::{
    CapabilityCall, CapabilityHost, HostCallError, ModuleRegistry, PolicyGuard,
};
use grapheme_sdk::{FuelBudget, GraphemeEngine};
use rndr_view::{AdapterSet, ElementAdapter};
use serde_json::Value as JsonValue;

use crate::load::Diagnostic;

/// Called with a fresh snapshot and the interpreter time that produced it.
///
/// `Err` means the snapshot must not be projected. The surface keeps the last
/// accepted tree and shows the diagnostic. Guest budgets use this. A normal
/// surface leaves it unset, so the check is not on that path.
pub(crate) type SnapshotGate =
    Arc<dyn Fn(&AppSnapshot, Duration) -> Result<(), Diagnostic> + Send + Sync>;

use crate::registry::AdapterRegistry;

type HostFactory = Arc<dyn Fn() -> Box<dyn CapabilityHost + Send> + Send + Sync>;
type Interceptor =
    Arc<dyn Fn(&CapabilityCall) -> Option<Result<JsonValue, HostCallError>> + Send + Sync>;
type RegistryHook = Box<dyn FnOnce(&mut ModuleRegistry) + Send>;

/// Host hooks for the engine that compiles and drives one surface.
///
/// [`GraphemeSurface::mount`](crate::GraphemeSurface::mount) uses
/// [`SurfaceBuilder::new`]. A host that needs a policy, a host factory, an
/// interceptor, or a module-registry edit starts from
/// [`GraphemeSurface::builder`](crate::GraphemeSurface::builder).
///
/// # `const` seeds
///
/// [`grapheme_runtime::StoreSession::with_consts`] accepts host values for
/// `const` fields. [`grapheme_sdk::GraphemeEngine::store_session`] does not
/// expose that argument: it always starts from
/// [`grapheme_runtime::StoreSession::new`]. Surfacing consts needs a change
/// in the published SDK. This builder does not vendor a second session type
/// to reach the runtime constructor.
pub struct SurfaceBuilder {
    policy_guard: Option<PolicyGuard>,
    host_factory: Option<HostFactory>,
    interceptor: Option<Interceptor>,
    registry: Option<RegistryHook>,
    /// Replaces the merged adapter catalog when set.
    catalog: Option<String>,
    /// Element adapters. The default set is the built-ins plus rndr_view v0.
    adapters: AdapterRegistry,
    /// Time interpreter calls on the session thread. Guest mounts set this.
    /// The default surface does not, so its worker never reads the clock.
    timed_evals: bool,
    /// When set, a snapshot that fails the gate is not projected.
    gate: Option<SnapshotGate>,
    /// Guest fuel. Unset on a normal surface, so that path does not count steps.
    fuel: Option<FuelBudget>,
}

impl Default for SurfaceBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl SurfaceBuilder {
    /// Default engine: the SDK builder with no host hooks.
    pub fn new() -> Self {
        Self {
            policy_guard: None,
            host_factory: None,
            interceptor: None,
            registry: None,
            catalog: None,
            adapters: AdapterRegistry::standard().clone(),
            timed_evals: false,
            gate: None,
            fuel: None,
        }
    }

    /// Fuel for every eval of the session this builder mounts.
    ///
    /// A normal surface leaves this unset. The interpreter then does not count
    /// steps and does not read a clock.
    pub(crate) fn with_fuel(mut self, budget: FuelBudget) -> Self {
        self.fuel = Some(budget);
        self
    }

    /// Time each interpreter eval on the session thread.
    ///
    /// The default worker does not read the clock. Guest mounts turn this on
    /// so a budget can see eval time without touching the normal surface path.
    pub(crate) fn time_evals(mut self) -> Self {
        self.timed_evals = true;
        self
    }

    pub(crate) fn evals_are_timed(&self) -> bool {
        self.timed_evals
    }

    /// Reject snapshots the closure returns `Err` for. They are not projected.
    pub(crate) fn snapshot_gate(mut self, gate: SnapshotGate) -> Self {
        self.gate = Some(gate);
        self
    }

    pub(crate) fn has_policy_guard(&self) -> bool {
        self.policy_guard.is_some()
    }

    pub(crate) fn take_gate(&mut self) -> Option<SnapshotGate> {
        self.gate.take()
    }

    /// Keep adapters and catalog elements named in `keep`.
    pub(crate) fn retain_adapters(mut self, keep: &std::collections::HashSet<String>) -> Self {
        self.adapters.retain_names(keep);
        if let Some(doc) = self.catalog.as_mut() {
            *doc = crate::registry::filter_catalog_json(doc, keep);
        }
        self
    }

    /// Run `first` before any interceptor already set. `Some` from `first` wins.
    pub(crate) fn chain_interceptor<F>(mut self, first: F) -> Self
    where
        F: Fn(&CapabilityCall) -> Option<Result<JsonValue, HostCallError>> + Send + Sync + 'static,
    {
        let first = Arc::new(first);
        let previous = self.interceptor.take();
        self.interceptor = Some(Arc::new(move |call| {
            if let Some(answer) = first(call) {
                return Some(answer);
            }
            match &previous {
                Some(prev) => prev(call),
                None => None,
            }
        }));
        self
    }

    /// Register one element. A name that is already registered is replaced,
    /// including its catalog entry, projector, and event routes.
    ///
    /// The merged catalog is what [`Self::mount`] passes to the compiler,
    /// unless [`Self::element_catalog`] replaced the document.
    pub fn register(mut self, adapter: ElementAdapter) -> Self {
        self.adapters.register(adapter);
        self
    }

    /// Register every adapter in `set`, in order.
    ///
    /// Same-name adapters are replaced. Last registration wins.
    /// `register_all(rndr_view::adapters())` on a fresh builder installs the
    /// v0 widgets. The default builder already includes them, then keeps
    /// grapheme-ui's `Text` and `Button` projectors on the v0 catalog entries
    /// so those two keep their current look. Those projectors will be removed
    /// once rndr_view's match that look. Calling this again replaces them.
    pub fn register_all(mut self, set: &AdapterSet) -> Self {
        self.adapters.register_all(set);
        self
    }

    /// Admission policy for capability calls (`http`, `tcp`, `smtp`, `sql`, …).
    ///
    /// An empty allow-list on [`PolicyGuard`] does not deny HTTP. Set
    /// `allowed_http_domains` to restrict hosts.
    pub fn policy_guard(mut self, guard: PolicyGuard) -> Self {
        self.policy_guard = Some(guard);
        self
    }

    /// Replace the stdlib host. The SDK calls the factory once per invoke.
    ///
    /// A pure `apply` stays on the typed lane and does not call the host.
    /// Capability ops such as `core.value` and `http.get` still do.
    pub fn host_factory<F>(mut self, factory: F) -> Self
    where
        F: Fn() -> Box<dyn CapabilityHost + Send> + Send + Sync + 'static,
    {
        self.host_factory = Some(Arc::new(factory));
        self
    }

    /// Override individual capability results. Return `None` to keep stdlib dispatch.
    pub fn capability_interceptor<F>(mut self, interceptor: F) -> Self
    where
        F: Fn(&CapabilityCall) -> Option<Result<JsonValue, HostCallError>> + Send + Sync + 'static,
    {
        self.interceptor = Some(Arc::new(interceptor));
        self
    }

    /// Edit the runtime module registry before the engine is built.
    pub fn configure_module_registry<F>(mut self, configure: F) -> Self
    where
        F: FnOnce(&mut ModuleRegistry) + Send + 'static,
    {
        self.registry = Some(Box::new(configure));
        self
    }

    /// Install the `browser.*` host module backed by `effects` on this surface.
    ///
    /// Native runners can pass [`crate::browser::headless_effects`] so programs
    /// using `browser.run_grapheme` or URL/clipboard helpers work outside a
    /// browser tab too.
    pub fn browser_effects(mut self, effects: Arc<dyn crate::browser::BrowserEffects>) -> Self {
        let previous = self.registry.take();
        self.registry = Some(Box::new(move |registry| {
            crate::browser::register_browser_module(registry);
            if let Some(prev) = previous {
                prev(registry);
            }
        }));
        self.chain_interceptor(move |call| {
            crate::browser::dispatch_browser_call(effects.as_ref(), call)
        })
    }

    /// Replace the merged adapter catalog for this surface's compile.
    ///
    /// `json` is a data-only catalog document (`$catalog`, elements, props,
    /// prop types, events, payload params). Projection still uses the
    /// registered adapters. An invalid document fails [`Self::mount`].
    /// Omit this to compile against the catalog merged from [`Self::register`]
    /// and [`Self::register_all`], whose `$catalog` is `grapheme-ui/v2`.
    /// A document that still names `grapheme-ui/v1` fails [`Self::mount`]
    /// with a diagnostic that points at v2. Button no longer accepts children,
    /// so v1 is not a silent alias.
    pub fn element_catalog(mut self, json: impl Into<String>) -> Self {
        self.catalog = Some(json.into());
        self
    }

    pub(crate) fn catalog_document(&self) -> String {
        self.catalog
            .clone()
            .unwrap_or_else(|| self.adapters.catalog_json())
    }

    pub(crate) fn adapters(&self) -> &AdapterRegistry {
        &self.adapters
    }

    pub(crate) fn engine(self) -> Result<GraphemeEngine, crate::GraphemeUiError> {
        let catalog = self.catalog_document();
        if crate::registry::catalog_id_retired(&catalog) {
            return Err(crate::GraphemeUiError::Usage(
                crate::registry::retired_catalog_diagnostic(),
            ));
        }
        let mut builder = GraphemeEngine::builder().element_catalog(&catalog)?;
        if let Some(guard) = self.policy_guard {
            builder = builder.with_policy_guard(guard);
        }
        if let Some(factory) = self.host_factory {
            builder = builder.with_host_factory(move || factory());
        }
        if let Some(interceptor) = self.interceptor {
            builder = builder.with_capability_interceptor(move |call| interceptor(call));
        }
        if let Some(configure) = self.registry {
            builder = builder.configure_module_registry(configure);
        }
        if let Some(fuel) = self.fuel {
            builder = builder.with_fuel(fuel);
        }
        Ok(builder.build())
    }
}
