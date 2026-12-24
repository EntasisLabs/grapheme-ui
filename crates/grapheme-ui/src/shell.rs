//! The standalone app shell: a host like any other.
//!
//! `grapheme-ui run`, `grapheme-ui dev`, `grapheme run` and `grapheme dev`
//! mount the program through [`crate::guest::mount_guest_with`], the same
//! path an rndr app uses for an agent-written script. The shell only differs
//! in owning the window and in its manifest.
//!
//! # What the default shell allows
//!
//! [`Shell::new`] uses [`GuestManifest::standalone`]:
//!
//! - every element in [`crate::AdapterRegistry::standard`], which includes the
//!   `rndr_view` catalog (`Card`, `Switch`, `Slider`, …) and the reading
//!   elements (`Scroll`, `Link`, `Markdown`, `CodeBlock`, `Image`);
//! - every op the program exposes or binds;
//! - every store field, for read and write;
//! - `style` roles resolved through the host `UiTheme`;
//! - [`crate::guest::Budgets::default`];
//! - no host I/O module, so no network.
//!
//! A standalone app that needs `http` (or `tcp`, `smtp`, `email`, `sql`,
//! `surreal`) grants it with [`Shell::manifest`] and sets
//! [`SurfaceBuilder::policy_guard`] explicitly. Granting a network module
//! without a guard is a mount error. The guard's own rules still apply: an
//! empty `allowed_http_domains` does not restrict hosts.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use rndr_core::{App, Entity, Schedule, World};

use crate::engine::SurfaceBuilder;
use crate::guest::{
    CapabilityGrant, GuestCode, GuestDiagnostic, GuestError, GuestHandle, GuestManifest,
    GuestSeverity, ReloadReport, mount_guest_with, with_guest,
};

/// Host I/O modules that reach the network. Granting one needs a policy guard.
pub const NETWORK_MODULES: &[&str] = &["http", "tcp", "smtp", "email", "sql", "surreal"];

/// Builder for the standalone host: engine hooks plus the guest manifest.
pub struct Shell {
    builder: SurfaceBuilder,
    manifest: GuestManifest,
    title: Option<String>,
    window_size: Option<(f32, f32)>,
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("manifest", &self.manifest)
            .field("policy_guard", &self.builder.has_policy_guard())
            .field("title", &self.title)
            .field("window_size", &self.window_size)
            .finish_non_exhaustive()
    }
}

impl Shell {
    /// [`SurfaceBuilder::new`] and [`GuestManifest::standalone`]. See the module docs.
    pub fn new() -> Self {
        Self::with_builder(SurfaceBuilder::new())
    }

    /// Keep the host hooks on `builder` (policy guard, capability
    /// interceptor, host factory, extra adapters) and use the default manifest.
    pub fn with_builder(builder: SurfaceBuilder) -> Self {
        Self {
            builder,
            manifest: GuestManifest::standalone(),
            title: None,
            window_size: None,
        }
    }

    /// Title-bar text for the `desktop` window loop. Defaults to the glyph name.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Initial inner size, in logical points, for the `desktop` window loop.
    /// Defaults to 1200 by 820.
    pub fn window_size(mut self, width: f32, height: f32) -> Self {
        self.window_size = Some((width, height));
        self
    }

    /// Replace the manifest, for example to grant `http` or narrow the catalog.
    pub fn manifest(mut self, manifest: GuestManifest) -> Self {
        self.manifest = manifest;
        self
    }

    /// Title and size set with [`Shell::title`] and [`Shell::window_size`].
    #[cfg(feature = "desktop")]
    pub(crate) fn window(&self) -> (Option<String>, Option<(f32, f32)>) {
        (self.title.clone(), self.window_size)
    }

    /// Manifest the program will be mounted under.
    pub fn allows(&self) -> &GuestManifest {
        &self.manifest
    }

    /// One line per grant, in the words the module docs use.
    pub fn describe(&self) -> String {
        describe_manifest(&self.manifest, self.builder.has_policy_guard())
    }

    /// Mount `source` under `parent` through the guest path.
    ///
    /// Compile errors and manifest refusals come back as [`GuestError`]
    /// diagnostics, positioned in `file` when one is given.
    pub fn mount(
        self,
        world: &mut World,
        parent: Entity,
        source: &str,
        file: Option<&Path>,
        glyph: Option<&str>,
    ) -> Result<GuestHandle, GuestError> {
        if let Some(diagnostic) =
            unguarded_network(&self.manifest, self.builder.has_policy_guard(), file)
        {
            return Err(GuestError {
                diagnostics: vec![diagnostic],
            });
        }
        mount_guest_with(
            self.builder,
            world,
            parent,
            source,
            file,
            &self.manifest,
            glyph,
        )
    }

    /// [`Shell::mount`] then [`GuestHandle::drive`].
    ///
    /// Returns the guest root, the key [`with_guest`] and [`install_dev_reload`] take.
    pub fn mount_driven(
        self,
        app: &mut App,
        parent: Entity,
        source: &str,
        file: Option<&Path>,
        glyph: Option<&str>,
    ) -> Result<Entity, GuestError> {
        let guest = self.mount(app.world_mut(), parent, source, file, glyph)?;
        let root = guest.root();
        guest.drive(app)?;
        Ok(root)
    }
}

fn unguarded_network(
    manifest: &GuestManifest,
    guarded: bool,
    file: Option<&Path>,
) -> Option<GuestDiagnostic> {
    if guarded {
        return None;
    }
    let CapabilityGrant::Only(modules) = &manifest.capabilities else {
        return None;
    };
    let network: Vec<&str> = modules
        .iter()
        .map(String::as_str)
        .filter(|module| NETWORK_MODULES.contains(module))
        .collect();
    if network.is_empty() {
        return None;
    }
    Some(GuestDiagnostic {
        file: file.map(|path| path.display().to_string()),
        line: None,
        column: None,
        code: GuestCode::Usage,
        severity: GuestSeverity::Refuse,
        message: format!(
            "shell_unguarded_network: the manifest grants {} without a policy guard",
            network.join(", ")
        ),
        help: Some(
            "set SurfaceBuilder::policy_guard (for example allowed_http_domains) and pass it to Shell::with_builder".into(),
        ),
    })
}

fn describe_manifest(manifest: &GuestManifest, guarded: bool) -> String {
    use crate::guest::{AllowList, ThemeGrant};

    fn list(allow: &AllowList<String>, all: &str) -> String {
        match allow {
            AllowList::All => all.to_string(),
            AllowList::Only(items) if items.is_empty() => "none".to_string(),
            AllowList::Only(items) => items.join(", "),
        }
    }

    let capabilities = match &manifest.capabilities {
        CapabilityGrant::None => "none (no network)".to_string(),
        CapabilityGrant::Only(items) if items.is_empty() => "none (no network)".to_string(),
        CapabilityGrant::Only(items) => items.join(", "),
    };
    let theme = match manifest.theme {
        ThemeGrant::None => "none",
        ThemeGrant::Roles => "style roles",
        ThemeGrant::Set => "set (refused at mount)",
    };
    let budgets = &manifest.budgets;
    let steps = budgets.max_steps.unwrap_or(crate::guest::DEFAULT_MAX_STEPS);
    format!(
        "components: {}\nops: {}\nread: {}\nwrite: {}\nhost I/O: {capabilities}\npolicy guard: {}\ntheme: {theme}\nbudgets: eval_time {:?}, max_nodes {}, max_steps {steps}",
        list(&manifest.components, "every registered element"),
        list(&manifest.ops, "all"),
        list(&manifest.data.read, "all fields"),
        list(&manifest.data.write, "all fields"),
        if guarded { "set" } else { "none" },
        budgets.eval_time,
        budgets.max_nodes,
    )
}

/// Reload `guest` and put every diagnostic of the report in the error overlay.
///
/// This is the dev loop's reload. A save that does not compile, or that
/// misses a budget and rolls back, leaves the last good tree up.
pub fn reload_with_overlay(
    guest: &mut GuestHandle,
    world: &mut World,
    source: &str,
    file: Option<&Path>,
) -> ReloadReport {
    let report = guest.reload(world, source, file);
    guest.show_report(world, &report);
    report
}

/// Outcome of the latest dev reload. Inserted by [`install_dev_reload`].
#[derive(Clone, Debug, Default)]
pub struct DevReloadStatus {
    /// Saves applied or rejected so far.
    pub reloads: u64,
    /// Report of the latest save.
    pub last: Option<ReloadReport>,
}

struct DevInbox {
    rx: Mutex<Receiver<String>>,
    path: Option<PathBuf>,
    root: Entity,
}

/// Reload the driven guest at `root` on Update with the latest source sent
/// on the returned channel.
///
/// The desktop `dev` loop feeds it from a file watcher. Tests send a string
/// and run a frame. Each reload goes through [`reload_with_overlay`] and is
/// recorded in [`DevReloadStatus`]; its diagnostics are also written to stderr.
pub fn install_dev_reload(app: &mut App, root: Entity, path: Option<&Path>) -> Sender<String> {
    let (tx, rx) = channel();
    app.world_mut().insert_resource(DevInbox {
        rx: Mutex::new(rx),
        path: path.map(Path::to_path_buf),
        root,
    });
    app.world_mut().insert_resource(DevReloadStatus::default());
    app.add_system(Schedule::Update, dev_reload);
    tx
}

fn dev_reload(world: &mut World) {
    let Some((source, path, root)) = ({
        let Some(inbox) = world.resource::<DevInbox>() else {
            return;
        };
        let latest = inbox.rx.lock().ok().and_then(|rx| rx.try_iter().last());
        latest.map(|source| (source, inbox.path.clone(), inbox.root))
    }) else {
        return;
    };
    let report = with_guest(world, root, |guest, world| {
        reload_with_overlay(guest, world, &source, path.as_deref())
    });
    let report = match report {
        Ok(report) => report,
        Err(err) => ReloadReport {
            applied: false,
            rolled_back: false,
            diagnostics: err.diagnostics,
        },
    };
    for diagnostic in &report.diagnostics {
        eprintln!("{diagnostic}");
    }
    if let Some(status) = world.resource_mut::<DevReloadStatus>() {
        status.reloads += 1;
        status.last = Some(report);
    }
}
