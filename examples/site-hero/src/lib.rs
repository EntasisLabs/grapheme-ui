//! A split-flap board for code, drawn by rndr on the page's canvas.
//!
//! The page hands over an atlas of opaque glyph tiles, rasterised in its own
//! code font, and a list of scenes: grids of tile numbers. [`Board::show`]
//! turns the cells that differ from one scene to the next and leaves the rest
//! still. Every flap half is one image quad cropped from the atlas, so a full
//! board of turning cells needs no offscreen group per cell, which
//! `rndr_kit::SplitFlap` and `Perspective` do.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use rndr_core::{
    App, Layout, LogicalSize, Rect, Schedule, Size, SurfaceSlot, Time, Wake, WindowConfig, World,
    frame_wake,
};
use rndr_paint::{Canvas, CanvasPainter, CanvasRegistry, ImageOp};

const SLOT: u64 = 1;
const ATLAS: u64 = 1;
/// Seconds one flap takes to fall.
const FALL: f64 = 0.13;
/// Seconds between neighbouring columns, and rows, starting to turn.
const COLUMN_DELAY: f64 = 0.014;
const ROW_DELAY: f64 = 0.07;
/// The most tiles a cell shows on the way to its new one.
const MOST_STEPS: u32 = 4;

/// Where tiles are in the atlas and how large they are on the page.
///
/// The first `tiles` tiles are cells at rest, the next `tiles` the same
/// glyphs on a raised card, and the one after those is the shade.
#[derive(Clone, Copy, Debug)]
pub struct Tiles {
    /// Tiles in each of the two sets. Tile 0 is blank.
    pub tiles: u32,
    /// Tiles per atlas row.
    pub across: u32,
    /// Atlas size in pixels.
    pub atlas: [u32; 2],
    /// Tile size in pixels.
    pub px: [u32; 2],
    /// Tile size on the page, in points.
    pub size: [f32; 2],
}

impl Tiles {
    /// The crop of `tile` between `from` and `to` of its height.
    fn uv(&self, tile: u32, from: f32, to: f32) -> [f32; 4] {
        let [w, h] = self.px.map(|v| v as f32);
        let x = (tile % self.across) as f32 * w;
        let y = (tile / self.across) as f32 * h;
        let [aw, ah] = self.atlas.map(|v| v as f32);
        [x / aw, (y + h * from) / ah, (x + w) / aw, (y + h * to) / ah]
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    from: u32,
    to: u32,
    start: f64,
    /// Flaps left to fall, the one to `to` last. Zero is at rest.
    steps: u32,
}

/// A grid of cells and the scenes it can show.
#[derive(Clone, Debug)]
pub struct Board {
    tiles: Tiles,
    columns: usize,
    scenes: Vec<Vec<u32>>,
    cells: Vec<Cell>,
    shown: usize,
}

impl Board {
    /// A board at rest on the first of `scenes`, `cells` tile numbers in rows
    /// of `columns`. `None` when the numbers do not fill whole scenes.
    pub fn new(tiles: Tiles, columns: usize, rows: usize, cells: &[u32]) -> Option<Self> {
        let len = columns.checked_mul(rows).filter(|len| *len > 0)?;
        if cells.is_empty() || cells.len() % len != 0 || cells.iter().any(|t| *t >= tiles.tiles) {
            return None;
        }
        let scenes: Vec<Vec<u32>> = cells.chunks(len).map(<[u32]>::to_vec).collect();
        let cells = scenes[0]
            .iter()
            .map(|tile| Cell {
                from: *tile,
                to: *tile,
                ..Cell::default()
            })
            .collect();
        Some(Self {
            tiles,
            columns,
            scenes,
            cells,
            shown: 0,
        })
    }

    /// Turn to `scene`, starting at `now` seconds.
    pub fn show(&mut self, scene: usize, now: f64) {
        let Some(next) = self.scenes.get(scene) else {
            return;
        };
        if scene == self.shown {
            return;
        }
        self.shown = scene;
        for (at, (cell, to)) in self.cells.iter_mut().zip(next).enumerate() {
            if cell.to == *to {
                continue;
            }
            let (row, column) = (at / self.columns, at % self.columns);
            *cell = Cell {
                from: cell.to,
                to: *to,
                start: now + column as f64 * COLUMN_DELAY + row as f64 * ROW_DELAY,
                steps: 1 + mix(at as u32, scene as u32) % MOST_STEPS,
            };
        }
    }

    /// Whether any cell is still to finish turning at `now`.
    pub fn turning(&self, now: f64) -> bool {
        self.cells
            .iter()
            .any(|c| c.steps > 0 && now < c.start + f64::from(c.steps) * FALL)
    }

    /// How many cells are part way through a turn at `now`.
    pub fn moving(&self, now: f64) -> usize {
        (0..self.cells.len())
            .filter(|at| self.pose(*at, now).2.is_some())
            .count()
    }

    /// The tile a cell turns from, the one it turns to, and how far the flap
    /// between them has fallen, `None` at rest.
    fn pose(&self, at: usize, now: f64) -> (u32, u32, Option<f32>) {
        let cell = &self.cells[at];
        let run = (now - cell.start) / FALL;
        if cell.steps == 0 || run >= f64::from(cell.steps) {
            return (cell.to, cell.to, None);
        }
        if run < 0.0 {
            return (cell.from, cell.from, None);
        }
        let step = run as u32;
        // Tile 0 is blank, so a card on the way always shows a glyph.
        let on_the_way = |step: u32| {
            1 + mix(at as u32, step.wrapping_add(cell.to << 8)) % (self.tiles.tiles - 1).max(1)
        };
        let from = if step == 0 {
            cell.from
        } else {
            on_the_way(step)
        };
        let to = if step + 1 == cell.steps {
            cell.to
        } else {
            on_the_way(step + 1)
        };
        (from, to, Some(run.fract() as f32))
    }

    /// Record the board as it is at `now`.
    pub fn draw(&self, canvas: &mut Canvas, now: f64) {
        let [w, h] = self.tiles.size;
        let half = h * 0.5;
        let card = self.tiles.tiles;
        let shade = card * 2;
        let backdrop = Rect {
            x: 0.0,
            y: 0.0,
            w: w * self.columns as f32,
            h: h * (self.cells.len() / self.columns) as f32,
        };
        canvas.image_opacity(ImageOp {
            id: ATLAS,
            dest: backdrop,
            uv: self.tiles.uv(0, 0.25, 0.75),
            radius: 0.0,
            opacity: 1.0,
            clip: None,
        });
        let mut put = |tile: u32, x: f32, y: f32, tall: f32, v: [f32; 2], opacity: f32| {
            canvas.image_opacity(ImageOp {
                id: ATLAS,
                dest: Rect { x, y, w, h: tall },
                uv: self.tiles.uv(tile, v[0], v[1]),
                radius: 0.0,
                opacity,
                clip: None,
            });
        };
        for at in 0..self.cells.len() {
            let x = (at % self.columns) as f32 * w;
            let y = (at / self.columns) as f32 * h;
            let (from, to, fallen) = self.pose(at, now);
            let Some(fallen) = fallen else {
                // rndr draws each image on its own, so a blank cell is left
                // to the backdrop.
                if to != 0 {
                    put(to, x, y, h, [0.0, 1.0], 1.0);
                }
                continue;
            };
            let (from, to) = (from + card, to + card);
            // The new top half and the old bottom half, then the flap over
            // them: the old top half until it is edge-on, the new bottom
            // half after. A cell is too narrow for its keystone to show, so
            // foreshortening is all the perspective it needs.
            put(to, x, y, half, [0.0, 0.5], 1.0);
            put(from, x, y + half, half, [0.5, 1.0], 1.0);
            let eased = fallen * fallen * (3.0 - 2.0 * fallen);
            let lean = (eased * std::f32::consts::PI).cos();
            let tall = half * lean.abs();
            let (tile, top, v) = if lean > 0.0 {
                (from, y + half - tall, [0.0, 0.5])
            } else {
                (to, y + half, [0.5, 1.0])
            };
            put(tile, x, top, tall, v, 1.0);
            put(shade, x, top, tall, v, 0.55 * (1.0 - lean.abs()));
        }
    }
}

/// A well-spread number from two, the same for the same two.
fn mix(a: u32, b: u32) -> u32 {
    let mut n = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    n ^= n >> 15;
    n = n.wrapping_mul(0xC2B2_AE3D);
    n ^ (n >> 13)
}

struct Painter;

impl CanvasPainter for Painter {
    fn paint(&self, world: &World, canvas: &mut Canvas) {
        if let Some(board) = world.resource::<Board>() {
            board.draw(canvas, now(world));
            PAINTS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The scene the page last asked for.
static WANTED: AtomicUsize = AtomicUsize::new(0);
/// Cells turning in the last frame, and frames painted, for the page to read.
static MOVING: AtomicUsize = AtomicUsize::new(0);
static PAINTS: AtomicUsize = AtomicUsize::new(0);
static WAKE: OnceLock<Arc<dyn Wake>> = OnceLock::new();

fn now(world: &World) -> f64 {
    world
        .resource::<Time>()
        .map_or(0.0, |t| t.now.as_secs_f64())
}

/// Head for the wanted scene, and ask for frames only while cells turn.
fn drive(world: &mut World) {
    let now = now(world);
    let _ = WAKE.set(frame_wake(world));
    let Some(board) = world.resource_mut::<Board>() else {
        return;
    };
    board.show(WANTED.load(Ordering::Relaxed), now);
    MOVING.store(board.moving(now), Ordering::Relaxed);
    // A second paint tells the page the first one reached the canvas.
    if board.turning(now) || PAINTS.load(Ordering::Relaxed) < 2 {
        frame_wake(world).wake();
    }
}

/// The board as an app in a window of its own size.
pub fn app(board: Board, atlas: Vec<u8>) -> Option<App> {
    let tiles = board.tiles;
    let rows = board.cells.len() / board.columns;
    let mut app = App::new();
    let world = app.world_mut();
    world.insert_resource(WindowConfig {
        title: "Grapheme".into(),
        size: LogicalSize {
            width: board.columns as f32 * tiles.size[0],
            height: rows as f32 * tiles.size[1],
        },
        resizable: false,
        ..WindowConfig::default()
    });
    rndr_render::load_rgba(world, ATLAS, tiles.atlas[0], tiles.atlas[1], atlas).ok()?;
    let mut registry = CanvasRegistry::new();
    registry.insert(SLOT, Painter);
    world.insert_resource(registry);
    world.insert_resource(board);
    app.add_system(Schedule::Startup, |world: &mut World| {
        world.spawn((
            Layout {
                width: Size::Fill,
                height: Size::Fill,
                ..Layout::column()
            },
            SurfaceSlot { id: SLOT },
        ));
    });
    app.add_system(Schedule::Update, drive);
    Some(app)
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;

    /// Draw on `<canvas id="rndr">`. False when the numbers do not add up.
    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        atlas: Vec<u8>,
        atlas_w: u32,
        atlas_h: u32,
        across: u32,
        tiles: u32,
        px_w: u32,
        px_h: u32,
        w: f32,
        h: f32,
        columns: usize,
        rows: usize,
        cells: Vec<u32>,
    ) -> bool {
        let tiles = Tiles {
            tiles,
            across,
            atlas: [atlas_w, atlas_h],
            px: [px_w, px_h],
            size: [w, h],
        };
        let Some(app) =
            Board::new(tiles, columns, rows, &cells).and_then(|board| app(board, atlas))
        else {
            return false;
        };
        rndr_render::run(app);
        true
    }

    /// Turn the board to `scene`.
    #[wasm_bindgen]
    pub fn show(scene: usize) {
        WANTED.store(scene, Ordering::Relaxed);
        if let Some(wake) = WAKE.get() {
            wake.wake();
        }
    }

    /// Frames painted so far.
    #[wasm_bindgen]
    pub fn paints() -> usize {
        PAINTS.load(Ordering::Relaxed)
    }

    /// Cells turning in the last frame.
    #[wasm_bindgen]
    pub fn moving() -> usize {
        MOVING.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Board {
        let tiles = Tiles {
            tiles: 8,
            across: 8,
            atlas: [80, 60],
            px: [10, 20],
            size: [10.0, 20.0],
        };
        Board::new(tiles, 3, 1, &[1, 2, 3, 1, 5, 3]).unwrap()
    }

    #[test]
    fn only_cells_that_differ_turn() {
        let mut board = board();
        board.show(1, 0.0);
        for step in 0..200 {
            let now = f64::from(step) * 0.01;
            assert_eq!(board.pose(0, now), (1, 1, None));
            assert_eq!(board.pose(2, now), (3, 3, None));
        }
        assert!(board.turning(0.0));
    }

    #[test]
    fn a_turn_starts_on_the_old_tile_and_ends_on_the_new() {
        let mut board = board();
        board.show(1, 1.0);
        assert_eq!(board.pose(1, 1.0), (2, 2, None));
        assert_eq!(board.pose(1, 1.0 + COLUMN_DELAY + 1e-6).0, 2);
        let done = 1.0 + COLUMN_DELAY + f64::from(MOST_STEPS) * FALL + 1e-6;
        assert_eq!(board.pose(1, done), (5, 5, None));
        assert!(!board.turning(done));
    }

    #[test]
    fn numbers_that_do_not_fit_are_refused() {
        let tiles = board().tiles;
        assert!(Board::new(tiles, 3, 1, &[1, 2]).is_none());
        assert!(Board::new(tiles, 3, 1, &[1, 2, 8]).is_none());
        assert!(Board::new(tiles, 0, 1, &[]).is_none());
    }
}
