//! One Update list for everything parked with `drive`.
//!
//! [`GraphemeSurface::drive`](crate::GraphemeSurface::drive) and
//! [`GuestHandle::drive`](crate::guest::GuestHandle::drive) push onto the same
//! list, and one system, [`drain_driven`], drains it in park order. Each item
//! keeps its own drain policy: a guest still applies its budgets, action log,
//! and derived edges inside its own drain.

use std::any::Any;

use rndr_core::{App, Schedule, World};

/// Something parked on a world and drained on every Update.
pub(crate) trait Driven: Any {
    /// Drain queued intents. Errors are reported by the item, never returned.
    fn drain(&mut self, world: &mut World);
}

struct DriveList(Vec<Box<dyn Driven>>);

/// Why [`with_driven`] found nothing.
pub(crate) enum Missing {
    /// Nothing was ever parked on this world.
    Empty,
    /// Items are parked, but none of type `T` matched.
    NoMatch,
}

/// Puts the taken list back, including when the caller panics.
struct Taken<'a> {
    world: &'a mut World,
    items: Vec<Box<dyn Driven>>,
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        let items = std::mem::take(&mut self.items);
        match self.world.local_mut::<DriveList>() {
            Some(slot) => {
                let added = std::mem::replace(&mut slot.0, items);
                slot.0.extend(added);
            }
            None => self.world.insert_local(DriveList(items)),
        }
    }
}

/// Park `item` on `app`, installing [`drain_driven`] the first time.
pub(crate) fn park(app: &mut App, item: Box<dyn Driven>) {
    if !app.world().has_local::<DriveList>() {
        app.world_mut().insert_local(DriveList(Vec::new()));
        app.add_system(Schedule::Update, drain_driven);
    }
    app.world_mut()
        .local_mut::<DriveList>()
        .expect("drive list was just inserted")
        .0
        .push(item);
}

/// Whether an item of type `T` is parked on `world`.
pub(crate) fn is_parked<T: Driven>(world: &World) -> bool {
    world.local::<DriveList>().is_some_and(|list| {
        list.0
            .iter()
            .any(|item| (item.as_ref() as &dyn Any).is::<T>())
    })
}

/// Update system installed by the first `drive` call on an app.
///
/// Drains every parked surface and guest, in the order they were parked. A
/// failure is printed and stored on that item; it stays parked.
pub fn drain_driven(world: &mut World) {
    let Some(items) = take(world) else {
        return;
    };
    let mut guard = Taken { world, items };
    let Taken { world, items } = &mut guard;
    for item in items.iter_mut() {
        item.drain(world);
    }
}

/// Run `f` with the first parked `T` that `pick` accepts.
///
/// The whole list is out of the world for the duration of `f`, so `f` may
/// borrow `world` exclusively. It is back when this returns, including when
/// `f` panics.
pub(crate) fn with_driven<T: Driven, R>(
    world: &mut World,
    pick: impl Fn(&T) -> bool,
    f: impl FnOnce(&mut T, &mut World) -> R,
) -> Result<R, Missing> {
    let items = take(world).ok_or(Missing::Empty)?;
    let mut guard = Taken { world, items };
    let Taken { world, items } = &mut guard;
    let item = items
        .iter_mut()
        .filter_map(|item| (item.as_mut() as &mut dyn Any).downcast_mut::<T>())
        .find(|item| pick(item))
        .ok_or(Missing::NoMatch)?;
    Ok(f(item, world))
}

fn take(world: &mut World) -> Option<Vec<Box<dyn Driven>>> {
    world
        .local_mut::<DriveList>()
        .map(|slot| std::mem::take(&mut slot.0))
}
