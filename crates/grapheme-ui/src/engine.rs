//! Engine options a host passes into [`crate::GraphemeSurface::mount`].
//!
//! The hooks are the public [`grapheme_sdk::GraphemeEngine`] builder. This
//! module does not construct a [`grapheme_runtime::StoreSession`] itself.

use std::sync::Arc;

pub use grapheme_runtime::{
    CapabilityCall, CapabilityHost, HostCallError, ModuleRegistry, PolicyGuard,
};
use grapheme_sdk::GraphemeEngine;
use rndr_view::{AdapterSet, ElementAdapter};
use serde_json::Value as JsonValue;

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
        }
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
        Ok(builder.build())
    }
}
