//! An rndr shell that mounts `examples/glass-panel.gr` in a region it owns.
//!
//! The host owns the window, the parent entity, and the theme. The guest is
//! interpreted. A second script that names `Slider` outside the granted
//! components is not mounted; its diagnostics are a host label the agent can
//! read. grapheme-ui does not talk to the agent. rndr does not depend on
//! grapheme.

use grapheme_ui::guest::{AllowList, CapabilityGrant, DataGrant, GuestManifest, mount_guest};
use grapheme_ui::install;
use rndr_core::{App, Entity, Label, Layout, Size, World};

const PANEL: &str = include_str!("../../../examples/glass-panel.gr");

const REJECTED: &str = r#"
state S { n: Int = 0 }
view V on S { Spinner }
glyph App on S { V }
"#;

struct Shell {
    guest: Entity,
    rejection: Entity,
}

fn manifest() -> GuestManifest {
    GuestManifest {
        components: AllowList::only([
            "layout".into(),
            "surfaces".into(),
            "controls".into(),
            "text".into(),
        ]),
        ops: AllowList::only(["SetOn".into(), "SetLevel".into()]),
        data: DataGrant {
            read: AllowList::only(["Panel.on".into(), "Panel.level".into()]),
            write: AllowList::only(["Panel.on".into(), "Panel.level".into()]),
        },
        capabilities: CapabilityGrant::None,
        ..GuestManifest::standalone()
    }
}

/// Host shell, a mounted glass panel, and the rejected script's diagnostics.
pub fn boot() -> App {
    let mut app = App::new();
    install(&mut app);
    let shell = app.world_mut().spawn((Layout {
        padding: 16.0,
        gap: 8.0,
        width: Size::Fill,
        height: Size::Fill,
        ..Layout::column()
    },));
    let title = app.world_mut().spawn((Label::new("Host region"),));
    rndr_core::set_parent(app.world_mut(), title, shell);

    let slot = app.world_mut().spawn((Layout {
        gap: 8.0,
        width: Size::Px(360.0),
        height: Size::Hug,
        ..Layout::column()
    },));
    rndr_core::set_parent(app.world_mut(), slot, shell);
    let guest = mount_guest(app.world_mut(), slot, PANEL, &manifest(), Some("PanelApp"))
        .expect("glass panel is inside the manifest");
    let guest_root = guest.root();
    guest.drive(&mut app).expect("park the guest");

    // Same manifest. Spinner is in the feedback group, which this manifest does
    // not grant. The error is a value on a host label. The panel above stays.
    let rejected = mount_guest(app.world_mut(), slot, REJECTED, &manifest(), None)
        .expect_err("Spinner is not in this manifest");
    let banner = app.world_mut().spawn((Label::new(rejected.to_string()),));
    rndr_core::set_parent(app.world_mut(), banner, shell);
    app.world_mut().insert_resource(Shell {
        guest: guest_root,
        rejection: banner,
    });
    app
}

/// Diagnostics for the script the manifest refused, as the host is showing them.
pub fn rejection(world: &World) -> String {
    let entity = world.resource::<Shell>().expect("shell").rejection;
    world
        .get::<Label>(entity)
        .map(|label| label.text.clone())
        .unwrap_or_default()
}

/// Root of the mounted guest.
pub fn guest_root(world: &World) -> Entity {
    world.resource::<Shell>().expect("shell").guest
}

/// Print the refused script and that the panel is mounted.
pub fn run_headless(app: &mut App) {
    app.update();
    println!("{}", rejection(app.world()));
    println!("guest root: {:?}", guest_root(app.world()));
}
