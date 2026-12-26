//! Split-flap text: a label whose characters turn over when it changes.
//!
//! `rndr_kit::SplitFlap` turns each half as a group of its own, which suits a
//! gate number and not a block of code. Here a turning character is a handful
//! of glyph quads (its halves, cropped by UV and foreshortened about the
//! hinge, and the cards behind them) written into the label's own
//! [`TextLayout`]. The page draws them with the rest of its text.

use rndr_core::{
    Color, Component, Entity, Label, LabelBox, Layout, PlacedGlyph, Rect, Size, Spans, TextLayout,
    TextOverflow, TextStyle, World,
};

use crate::text::PageText;

/// Seconds one flap takes to fall.
const FALL: f64 = 0.13;
/// Seconds between neighbouring columns, and rows, starting to turn.
const COLUMN_DELAY: f64 = 0.014;
const ROW_DELAY: f64 = 0.07;
/// The most cards a cell shows on the way to its new one.
const MOST_STEPS: u32 = 4;
/// What the cards on the way carry.
const DRUM: &str = "abcdefghijklmnopqrstuvwxyz{}()|>=";

/// Colour of the cards behind turning characters.
#[derive(Clone, Copy, Debug)]
pub struct Cards(pub Color);

#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Top left of the cell from the text origin.
    at: [f32; 2],
    from: Option<PlacedGlyph>,
    to: Option<PlacedGlyph>,
    start: f64,
    /// Cards left to fall. Zero is at rest.
    steps: u32,
    seed: u32,
}

/// Turns the characters of the [`Label`] on the same entity.
#[derive(Clone, Debug)]
pub struct Flap {
    cards: Cards,
    text: String,
    colors: Vec<Option<Color>>,
    cells: Vec<Cell>,
    /// Cell size, and the glyphs of [`DRUM`] placed in a cell at the origin.
    size: [f32; 2],
    drum: Vec<PlacedGlyph>,
    turns: u32,
    running: bool,
    started: bool,
    roll: bool,
    /// Text size, line height and wrap width the cells were laid out at.
    fit: [f32; 3],
}

impl Component for Flap {}

impl Flap {
    pub fn new(cards: Cards) -> Self {
        Self {
            cards,
            text: String::new(),
            colors: Vec::new(),
            cells: Vec::new(),
            size: [0.0; 2],
            drum: Vec::new(),
            turns: 0,
            running: false,
            started: false,
            roll: false,
            fit: [0.0; 3],
        }
    }

    /// Turn every character once round, back to itself.
    pub fn roll(&mut self) {
        self.roll = true;
    }

    #[cfg(test)]
    pub(crate) fn fit(&self) -> [f32; 3] {
        self.fit
    }

    /// Cells part way through a turn at `now`.
    pub fn moving(&self, now: f64) -> usize {
        self.cells
            .iter()
            .filter(|c| c.fallen(now).is_some())
            .count()
    }

    fn turning(&self, now: f64) -> bool {
        self.cells
            .iter()
            .any(|c| c.steps > 0 && now < c.start + f64::from(c.steps) * FALL)
    }

    /// Head for `layout`, the plain layout of `text`.
    fn head_for(&mut self, layout: &TextLayout, now: f64, every: bool) {
        let old = std::mem::take(&mut self.cells);
        self.turns = self.turns.wrapping_add(1);
        let [w, h] = self.size;
        let place = |x: f32, y: f32| [(x / w).round() as i32, (y / h).round() as i32];
        let mut next: Vec<([i32; 2], Option<PlacedGlyph>)> = Vec::new();
        for line in &layout.lines {
            for glyph in &layout.glyphs {
                if glyph.start < line.start || glyph.end > line.end {
                    continue;
                }
                let Some((_, x)) = line.edges.iter().find(|(byte, _)| *byte == glyph.start) else {
                    continue;
                };
                next.push((place(*x, line.y), Some(*glyph)));
            }
        }
        for cell in &old {
            let at = place(cell.at[0], cell.at[1]);
            if cell.to.is_some() && !next.iter().any(|(other, _)| *other == at) {
                next.push((at, None));
            }
        }
        self.cells = next
            .into_iter()
            .map(|([column, row], to)| {
                let at = [column as f32 * w, row as f32 * h];
                let from = old
                    .iter()
                    .find(|c| place(c.at[0], c.at[1]) == [column, row])
                    .and_then(|c| c.to);
                let same = from.map(|g| (g.ch, g.color)) == to.map(|g| (g.ch, g.color));
                let seed = mix((row as u32) << 8 | column as u32 & 0xFF, self.turns);
                let turns = self.started && (every || !same);
                Cell {
                    at,
                    from,
                    to,
                    start: now + f64::from(column) * COLUMN_DELAY + f64::from(row) * ROW_DELAY,
                    steps: if turns { 1 + seed % MOST_STEPS } else { 0 },
                    seed,
                }
            })
            .collect();
        self.running = self.turning(now);
        self.started = true;
    }

    /// The glyphs of the label as it looks at `now`.
    fn pose(&self, now: f64, solid: [f32; 4]) -> Vec<PlacedGlyph> {
        let mut out = Vec::with_capacity(self.cells.len() * 2);
        for cell in &self.cells {
            let Some((step, fallen)) = cell.fallen(now) else {
                let done = cell.steps == 0 || now >= cell.start;
                out.extend(if done { cell.to } else { cell.from });
                continue;
            };
            let from = if step == 0 {
                cell.from
            } else {
                self.on_the_way(cell, step)
            };
            let to = if step + 1 == cell.steps {
                cell.to
            } else {
                self.on_the_way(cell, step + 1)
            };
            let hinge = cell.at[1] + self.size[1] * 0.5;
            // The new top half and the old bottom half, then the flap over
            // them: the old top half until it is edge-on, the new bottom half
            // after. A cell is too narrow for its keystone to show, so
            // foreshortening is all the perspective it needs.
            self.half(&mut out, cell, to, hinge, true, 1.0, 0.0, solid);
            self.half(&mut out, cell, from, hinge, false, 1.0, 0.0, solid);
            let eased = fallen * fallen * (3.0 - 2.0 * fallen);
            let lean = (eased * std::f32::consts::PI).cos();
            let shade = 0.55 * (1.0 - lean.abs());
            let (glyph, top) = if lean > 0.0 {
                (from, true)
            } else {
                (to, false)
            };
            self.half(&mut out, cell, glyph, hinge, top, lean.abs(), shade, solid);
        }
        out
    }

    /// A card on the way, in the colour the cell is heading for.
    fn on_the_way(&self, cell: &Cell, step: u32) -> Option<PlacedGlyph> {
        let pick = mix(cell.seed, step) as usize % self.drum.len().max(1);
        let glyph = *self.drum.get(pick)?;
        Some(PlacedGlyph {
            x: glyph.x + cell.at[0],
            y: glyph.y + cell.at[1],
            color: cell.to.or(cell.from).and_then(|g| g.color),
            ..glyph
        })
    }

    /// One half of a card and of the glyph on it, `squash` of its height left.
    #[allow(clippy::too_many_arguments)]
    fn half(
        &self,
        out: &mut Vec<PlacedGlyph>,
        cell: &Cell,
        glyph: Option<PlacedGlyph>,
        hinge: f32,
        top: bool,
        squash: f32,
        shade: f32,
        solid: [f32; 4],
    ) {
        let [w, h] = self.size;
        // A sliver of the panel shows between cards, and along the hinge.
        let (from, to) = if top {
            (hinge - h * 0.5 + 0.5, hinge - 0.5)
        } else {
            (hinge + 0.5, hinge + h * 0.5 - 0.5)
        };
        let lean = |y: f32| hinge + (y - hinge) * squash;
        let dim = |c: Color| Color {
            r: c.r * (1.0 - shade),
            g: c.g * (1.0 - shade),
            b: c.b * (1.0 - shade),
            a: c.a,
        };
        let card = PlacedGlyph {
            start: 0,
            end: 0,
            ch: ' ',
            x: cell.at[0] + 0.5,
            y: lean(from),
            w: (w - 1.0).max(0.0),
            h: lean(to) - lean(from),
            uv: solid,
            color: Some(dim(self.cards.0)),
            face: 0,
            weight: 400,
            atlas: 0,
        };
        out.push(card);
        let Some(glyph) = glyph.filter(|g| g.h > 0.0) else {
            return;
        };
        let (cut_top, cut_end) = (glyph.y.max(from), (glyph.y + glyph.h).min(to));
        if cut_end <= cut_top {
            return;
        }
        let [u0, v0, u1, v1] = glyph.uv;
        let v = |y: f32| v0 + (v1 - v0) * (y - glyph.y) / glyph.h;
        out.push(PlacedGlyph {
            y: lean(cut_top),
            h: lean(cut_end) - lean(cut_top),
            uv: [u0, v(cut_top), u1, v(cut_end)],
            color: glyph.color.map(dim),
            ..glyph
        });
    }
}

impl Cell {
    /// Which card is falling at `now`, and how far. `None` at rest.
    fn fallen(&self, now: f64) -> Option<(u32, f32)> {
        let run = (now - self.start) / FALL;
        (self.steps > 0 && run >= 0.0 && run < f64::from(self.steps))
            .then(|| (run as u32, run.fract() as f32))
    }
}

/// A well-spread number from two, the same for the same two.
fn mix(a: u32, b: u32) -> u32 {
    let mut n = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    n ^= n >> 15;
    n = n.wrapping_mul(0xC2B2_AE3D);
    n ^ (n >> 13)
}

/// Turn every [`Flap`] to its label. Returns whether any is still moving.
///
/// Runs after the program has written its labels and before layout.
pub fn drive(world: &mut World, engine: &PageText, now: f64) -> bool {
    engine.clear_poses();
    let mut busy = false;
    for entity in world.entities_with::<Flap>() {
        let Some(mut flap) = world.get::<Flap>(entity).cloned() else {
            continue;
        };
        busy |= turn(world, entity, &mut flap, engine, now);
        world.insert(entity, flap);
    }
    busy
}

/// The width a label's text wraps at. A label that hugs its text has none: its
/// width follows the text, so it would count every change as a new fit.
fn wrap_width(world: &World, entity: Entity) -> f32 {
    let fills = world
        .get::<Layout>(entity)
        .is_some_and(|l| l.width != Size::Hug);
    let wraps = world
        .get::<Label>(entity)
        .is_some_and(|l| l.overflow == TextOverflow::Wrap);
    let inset = world.get::<LabelBox>(entity).map_or(0.0, |b| b.inset_x);
    match world.get::<Rect>(entity) {
        Some(rect) if fills && wraps && rect.w > 0.0 => rect.w - 2.0 * inset,
        _ => f32::INFINITY,
    }
}

fn turn(world: &mut World, entity: Entity, flap: &mut Flap, engine: &PageText, now: f64) -> bool {
    use rndr_core::TextEngine;
    let Some(label) = world.get::<Label>(entity) else {
        return false;
    };
    let (text, tint) = (label.text.clone(), label.color);
    let runs = world
        .get::<Spans>(entity)
        .map(|s| s.runs.clone())
        .unwrap_or_default();
    let colors: Vec<Option<Color>> = std::iter::once(tint)
        .chain(runs.iter().map(|r| Some(r.color)))
        .collect();
    let every = std::mem::take(&mut flap.roll);
    let style = world.get::<TextStyle>(entity).cloned().unwrap_or_default();
    let width = wrap_width(world, entity);
    let fit = [style.size, engine.line_height(&style), width];
    if fit != flap.fit {
        // Laid out anew, not changed: nothing to turn.
        *flap = Flap {
            fit,
            ..Flap::new(flap.cards)
        };
    }
    let changed = text != flap.text || colors != flap.colors;
    if changed || every {
        flap.size = [
            engine.unit_advance(&style).max(1.0),
            engine.line_height(&style).max(1.0),
        ];
        flap.drum = DRUM
            .char_indices()
            .filter_map(|(at, _)| {
                engine
                    .layout(&DRUM[at..=at], &style, &[], f32::INFINITY)
                    .glyphs
                    .first()
                    .copied()
            })
            .collect();
        let mut layout = engine.layout(&text, &style, &runs, width);
        // A dimmed glyph needs a colour of its own to dim.
        for glyph in &mut layout.glyphs {
            glyph.color = glyph.color.or(tint);
        }
        flap.head_for(&layout, now, every);
        (flap.text, flap.colors) = (text.clone(), colors);
    }
    if !flap.running {
        return false;
    }
    // One more pass after the last card, to leave the plain text behind.
    flap.running = flap.turning(now);
    let glyphs = flap.pose(now, engine.solid());
    if changed {
        engine.pose(&text, glyphs);
    } else if let Some(layout) = world.get_mut::<TextLayout>(entity) {
        layout.glyphs = glyphs;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::{engine, mono};
    use rndr_core::TextEngine;

    const SOLID: [f32; 4] = [0.5, 0.0, 1.0, 1.0];

    fn turned(from: &str, to: &str) -> Flap {
        let engine = engine();
        let mut flap = Flap::new(Cards(Color::rgba(0.2, 0.2, 0.2, 1.0)));
        flap.size = [6.0, 10.0];
        flap.drum = engine.layout("x", &mono(), &[], 100.0).glyphs;
        flap.head_for(&engine.layout(from, &mono(), &[], 100.0), 0.0, false);
        flap.head_for(&engine.layout(to, &mono(), &[], 100.0), 1.0, false);
        flap
    }

    fn text(glyphs: &[PlacedGlyph]) -> String {
        glyphs.iter().map(|g| g.ch).collect()
    }

    #[test]
    fn the_first_text_is_shown_and_not_turned() {
        let mut flap = Flap::new(Cards(Color::rgba(0.0, 0.0, 0.0, 1.0)));
        flap.size = [6.0, 10.0];
        flap.head_for(&engine().layout("abc", &mono(), &[], 100.0), 0.0, false);
        assert!(!flap.turning(0.0));
        assert_eq!(text(&flap.pose(0.0, SOLID)), "abc");
    }

    #[test]
    fn only_characters_that_differ_turn() {
        let flap = turned("abc", "axc");
        assert_eq!(text(&flap.pose(1.0, SOLID)), "abc");
        assert_eq!(flap.cells.iter().filter(|c| c.steps > 0).count(), 1);
        let end = 1.0 + COLUMN_DELAY + f64::from(MOST_STEPS) * FALL + 1e-6;
        assert!(!flap.turning(end));
        assert_eq!(text(&flap.pose(end, SOLID)), "axc");
    }

    #[test]
    fn a_character_with_nothing_after_it_turns_to_blank() {
        let flap = turned("ab\ncd", "a");
        let end = 1.0 + ROW_DELAY + 2.0 * COLUMN_DELAY + f64::from(MOST_STEPS) * FALL;
        assert_eq!(text(&flap.pose(end, SOLID)), "a");
        assert_eq!(flap.cells.iter().filter(|c| c.steps > 0).count(), 3);
    }

    #[test]
    fn flaps_stay_inside_their_cell() {
        let flap = turned("a", "b");
        for step in 0..60 {
            for glyph in flap.pose(1.0 + f64::from(step) * 0.01, SOLID) {
                assert!(
                    glyph.y >= -1e-3 && glyph.y + glyph.h <= 10.0 + 1e-3,
                    "{glyph:?}"
                );
                assert!(glyph.h >= 0.0);
            }
        }
    }
}
