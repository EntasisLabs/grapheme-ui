//! Text shaped from an atlas the page rasterised in its own fonts.
//!
//! rndr's `parley` feature embeds about 6 MB of faces. The browser already
//! has the ones this page uses, so [`PageText`] is a [`TextEngine`] over
//! glyphs the page drew with a 2D canvas. rndr uploads a custom engine's
//! atlas once, at startup, so every glyph has to be known by then:
//! [`PageText::recording`] lays the page out once to learn which faces and
//! characters it asks for.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard};

use rndr_core::{
    ColorAtlas, Font, FontAtlas, FontStyle, PlacedGlyph, TextAlign, TextEngine, TextHighlight,
    TextLayout, TextLine, TextMeasure, TextSpan, TextStyle,
};
use serde::{Deserialize, Serialize};

/// Characters any label may come to show, whatever the first layout asked for.
const ALWAYS: std::ops::RangeInclusive<char> = ' '..='~';

/// One size of one cut, as the page has to rasterise it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FaceKey {
    /// The code face, not the text face.
    pub mono: bool,
    pub italic: bool,
    pub weight: u16,
    /// Em size in hundredths of a point.
    pub size: u32,
}

impl FaceKey {
    fn points(self) -> f32 {
        self.size as f32 / 100.0
    }
}

/// What the page must draw for one face.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub face: Option<FaceKey>,
    pub chars: String,
    /// Neighbours seen in proportional text, for kerning. Two characters each.
    pub pairs: Vec<String>,
}

/// Glyph box and advance in points at the face's size, with its atlas pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Glyph {
    pub ch: char,
    pub advance: f32,
    /// Left and top of the box from the pen and the baseline.
    pub left: f32,
    pub top: f32,
    pub w: f32,
    pub h: f32,
    pub uv: [f32; 4],
}

/// One rasterised face.
#[derive(Clone, Debug, Deserialize)]
pub struct Drawn {
    pub face: FaceKey,
    pub ascent: f32,
    pub descent: f32,
    pub glyphs: Vec<Glyph>,
    pub kerns: Vec<(char, char, f32)>,
}

/// Everything the page rasterised.
#[derive(Clone, Debug, Deserialize)]
pub struct Sheet {
    pub width: u32,
    pub height: u32,
    /// UV of a fully covered texel.
    pub solid: [f32; 4],
    pub faces: Vec<Drawn>,
}

struct Face {
    ascent: f32,
    descent: f32,
    glyphs: HashMap<char, Glyph>,
    kerns: HashMap<(char, char), f32>,
}

/// Characters, and neighbours for kerning, asked of one face.
type Wanted = (BTreeSet<char>, BTreeSet<(char, char)>);

#[derive(Default)]
struct Asked(BTreeMap<FaceKey, Wanted>);

/// A [`TextEngine`] over a [`Sheet`].
pub struct PageText {
    faces: BTreeMap<FaceKey, Face>,
    atlas: Arc<FontAtlas>,
    solid: [f32; 4],
    asked: Option<Mutex<Asked>>,
    /// Glyphs to hand out in place of a text's own on its next layout.
    posed: Mutex<HashMap<String, Vec<PlacedGlyph>>>,
    /// rndr measures every label in every frame, several times over.
    measured: Mutex<HashMap<u64, TextMeasure>>,
}

/// Measures kept before starting over. A resize asks for new ones.
const MEASURES: usize = 4096;

fn measure_key(text: &str, style: &TextStyle, runs: &[TextSpan], max_width: f32) -> u64 {
    let mut hash = DefaultHasher::new();
    text.hash(&mut hash);
    key_of(style, None).hash(&mut hash);
    max_width.to_bits().hash(&mut hash);
    style.letter_spacing.to_bits().hash(&mut hash);
    style.paragraph_spacing.to_bits().hash(&mut hash);
    style.line_height.map(f32::to_bits).hash(&mut hash);
    for run in runs {
        (run.start, run.end, key_of(style, Some(run))).hash(&mut hash);
    }
    hash.finish()
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl PageText {
    /// An engine with no glyphs that notes what it is asked for.
    pub fn recording() -> Self {
        Self {
            faces: BTreeMap::new(),
            atlas: Arc::new(FontAtlas {
                width: 1,
                height: 1,
                r8: Arc::from([255u8].as_slice()),
            }),
            solid: [0.0, 0.0, 1.0, 1.0],
            asked: Some(Mutex::default()),
            posed: Mutex::default(),
            measured: Mutex::default(),
        }
    }

    /// The faces recorded so far.
    pub fn asks(&self) -> Vec<Ask> {
        let Some(asked) = &self.asked else {
            return Vec::new();
        };
        locked(asked)
            .0
            .iter()
            .map(|(face, (chars, pairs))| Ask {
                face: Some(*face),
                chars: ALWAYS
                    .chain(chars.iter().copied().filter(|c| !ALWAYS.contains(c)))
                    .collect(),
                pairs: pairs.iter().map(|(a, b)| format!("{a}{b}")).collect(),
            })
            .collect()
    }

    /// An engine over what the page drew. `None` when `r8` is not the size
    /// the sheet says or there is no face in it.
    pub fn new(sheet: Sheet, r8: Vec<u8>) -> Option<Self> {
        if sheet.faces.is_empty() || r8.len() != sheet.width as usize * sheet.height as usize {
            return None;
        }
        let faces = sheet
            .faces
            .into_iter()
            .map(|drawn| {
                let face = Face {
                    ascent: drawn.ascent,
                    descent: drawn.descent,
                    glyphs: drawn.glyphs.into_iter().map(|g| (g.ch, g)).collect(),
                    kerns: drawn
                        .kerns
                        .into_iter()
                        .map(|(a, b, k)| ((a, b), k))
                        .collect(),
                };
                (drawn.face, face)
            })
            .collect();
        Some(Self {
            faces,
            atlas: Arc::new(FontAtlas {
                width: sheet.width,
                height: sheet.height,
                r8: r8.into(),
            }),
            solid: sheet.solid,
            asked: None,
            posed: Mutex::default(),
            measured: Mutex::default(),
        })
    }

    /// Lay `text` out once with `glyphs` in place of its own. A label whose
    /// text just changed is shaped after every system has run, so this is how
    /// its first frame can still show the old text.
    pub fn pose(&self, text: &str, glyphs: Vec<PlacedGlyph>) {
        locked(&self.posed).insert(text.to_owned(), glyphs);
    }

    /// Forget poses no layout asked for.
    pub fn clear_poses(&self) {
        locked(&self.posed).clear();
    }

    /// UV of a fully covered texel.
    pub fn solid(&self) -> [f32; 4] {
        self.solid
    }

    /// The drawn face nearest to what `key` wants, and the scale to its size.
    fn face(&self, key: FaceKey) -> Option<(&Face, f32)> {
        if let Some(face) = self.faces.get(&key) {
            return Some((face, 1.0));
        }
        let far = |other: &FaceKey| {
            let cut = u32::from(other.mono != key.mono) * 4 + u32::from(other.italic != key.italic);
            let size = (other.points() / key.points()).ln().abs();
            (cut, other.weight.abs_diff(key.weight), size)
        };
        let (found, face) = self.faces.iter().min_by(|(a, _), (b, _)| {
            let (a, b) = (far(a), far(b));
            (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
        })?;
        Some((face, key.points() / found.points()))
    }

    fn ask(&self, key: FaceKey, ch: char, before: Option<char>) {
        let Some(asked) = &self.asked else { return };
        let mut asked = locked(asked);
        let (chars, pairs) = asked.0.entry(key).or_default();
        chars.insert(ch);
        if let Some(before) = before.filter(|b| !key.mono && *b != ' ' && ch != ' ') {
            pairs.insert((before, ch));
        }
    }

    fn metrics(&self, key: FaceKey) -> (f32, f32) {
        self.face(key)
            .map_or((key.points(), key.points() * 0.3), |(face, scale)| {
                (face.ascent * scale, face.descent * scale)
            })
    }

    fn advance(&self, key: FaceKey, ch: char, before: Option<char>) -> f32 {
        let Some((face, scale)) = self.face(key) else {
            return key.points() * if key.mono { 0.6 } else { 0.5 };
        };
        let kern = before
            .and_then(|b| face.kerns.get(&(b, ch)))
            .copied()
            .unwrap_or(0.0);
        let glyph = face.glyphs.get(&ch).or_else(|| face.glyphs.get(&'?'));
        (glyph.map_or(0.0, |g| g.advance) + kern) * scale
    }
}

fn key_of(style: &TextStyle, span: Option<&TextSpan>) -> FaceKey {
    let family = span
        .and_then(|s| s.family.as_deref())
        .unwrap_or(&style.family);
    let mono = family.to_ascii_lowercase().contains("mono");
    let weight = span.and_then(|s| s.weight).unwrap_or(style.weight);
    FaceKey {
        mono,
        italic: style.style != FontStyle::Normal || span.is_some_and(|s| s.italic),
        weight,
        size: (style.size.max(1.0) * 100.0).round() as u32,
    }
}

/// One character with its face and the pen advance to the next.
struct Placed<'a> {
    at: usize,
    ch: char,
    key: FaceKey,
    span: Option<&'a TextSpan>,
    advance: f32,
}

impl PageText {
    fn placed<'a>(&self, text: &str, style: &TextStyle, runs: &'a [TextSpan]) -> Vec<Placed<'a>> {
        let mut out: Vec<Placed<'a>> = Vec::with_capacity(text.len());
        for (at, ch) in text.char_indices() {
            let span = runs.iter().rev().find(|s| s.start <= at && at < s.end);
            let key = key_of(style, span);
            let before = out
                .last()
                .filter(|p| p.key == key && p.ch != '\n')
                .map(|p| p.ch);
            let advance = if ch == '\n' {
                0.0
            } else {
                self.ask(key, ch, before);
                self.advance(key, ch, before) + style.letter_spacing
            };
            out.push(Placed {
                at,
                ch,
                key,
                span,
                advance,
            });
        }
        out
    }

    /// `(first, end, next)` indices of each line: drawn up to `end`, with the
    /// following line from `next`.
    fn lines(placed: &[Placed<'_>], max_width: f32, spacing: f32) -> Vec<(usize, usize, usize)> {
        let mut out = Vec::new();
        let mut first = 0;
        let mut pen = 0.0;
        // Where the line can break: one past the last space.
        let mut fold = None;
        let mut i = 0;
        while i < placed.len() {
            let p = &placed[i];
            if p.ch == '\n' {
                out.push((first, i, i + 1));
                (first, pen, fold) = (i + 1, 0.0, None);
                i += 1;
                continue;
            }
            // The width of a line leaves out the spacing after its last
            // character. Half a hundredth forgives a width measured from this same text.
            if p.ch != ' ' && i > first && pen + p.advance - spacing > max_width + 0.005 {
                let next = fold.unwrap_or(i);
                let mut end = next;
                while end > first && placed[end - 1].ch == ' ' {
                    end -= 1;
                }
                out.push((first, end, next));
                pen = placed[next..i].iter().map(|p| p.advance).sum();
                (first, fold) = (next, None);
                continue;
            }
            pen += p.advance;
            if p.ch == ' ' {
                fold = Some(i + 1);
            }
            i += 1;
        }
        out.push((first, placed.len(), placed.len()));
        out
    }
}

impl TextEngine for PageText {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn layout(
        &self,
        text: &str,
        style: &TextStyle,
        runs: &[TextSpan],
        max_width: f32,
    ) -> TextLayout {
        let placed = self.placed(text, style, runs);
        let base = key_of(style, None);
        let (ascent, descent) = self.metrics(base);
        let tall = style.line_box().unwrap_or(ascent + descent);
        let baseline = (tall - ascent - descent) * 0.5 + ascent;
        let byte = |i: usize| placed.get(i).map_or(text.len(), |p| p.at);
        let mut glyphs = Vec::with_capacity(placed.len());
        let mut lines = Vec::new();
        let (mut y, mut widest) = (0.0f32, 0.0f32);
        for (first, end, _) in Self::lines(&placed, max_width, style.letter_spacing) {
            if first > 0 && placed[first - 1].ch == '\n' {
                y += style.paragraph_spacing;
            }
            let run = &placed[first..end];
            let mut width: f32 = run.iter().map(|p| p.advance).sum();
            if !run.is_empty() {
                width -= style.letter_spacing;
            }
            let spare = if max_width.is_finite() {
                (max_width - width).max(0.0)
            } else {
                0.0
            };
            let mut x = match style.align {
                TextAlign::Center => spare * 0.5,
                TextAlign::End => spare,
                _ => 0.0,
            };
            let mut edges = vec![(byte(first), x)];
            for p in run {
                let after = p.at + p.ch.len_utf8();
                if let Some((face, scale)) = self.face(p.key)
                    && let Some(g) = face.glyphs.get(&p.ch).or_else(|| face.glyphs.get(&'?'))
                    && g.w > 0.0
                {
                    glyphs.push(PlacedGlyph {
                        start: p.at,
                        end: after,
                        ch: p.ch,
                        x: x + g.left * scale,
                        y: y + baseline + g.top * scale,
                        w: g.w * scale,
                        h: g.h * scale,
                        uv: g.uv,
                        color: p.span.map(|s| s.color),
                        face: 0,
                        weight: p.key.weight,
                        atlas: 0,
                    });
                }
                x += p.advance;
                edges.push((after, x));
            }
            lines.push(TextLine {
                start: byte(first),
                end: byte(end),
                y,
                h: tall,
                baseline,
                underline_thickness: (style.size / 14.0).max(1.0),
                underline_offset: (style.size / 9.0).max(1.0),
                width,
                edges,
            });
            widest = widest.max(width);
            y += tall;
        }
        if let Some(posed) = locked(&self.posed).remove(text) {
            glyphs = posed;
        }
        let mut layout = TextLayout::shaped(glyphs, lines, widest, y);
        for span in runs {
            let Some(color) = span.highlight else {
                continue;
            };
            for area in layout.selection_boxes(span.start, span.end) {
                layout.highlights.push(TextHighlight {
                    x: area.x,
                    y: area.y,
                    w: area.w,
                    h: area.h,
                    color,
                });
            }
        }
        layout
    }

    // The builtin cache is not worth copying: rndr keeps the layout of every
    // label that did not change.
    fn touch_cached(&self, _: &str, _: &TextStyle, _: &[TextSpan], _: f32) {}

    fn measure(
        &self,
        text: &str,
        style: &TextStyle,
        runs: &[TextSpan],
        max_width: f32,
    ) -> TextMeasure {
        // A recording has to see every request.
        let key = measure_key(text, style, runs, max_width);
        if self.asked.is_none()
            && let Some(known) = locked(&self.measured).get(&key)
        {
            return *known;
        }
        let placed = self.placed(text, style, runs);
        let lines = Self::lines(&placed, max_width, style.letter_spacing);
        let mut width = 0.0f32;
        let mut gaps = 0.0;
        for (first, end, _) in &lines {
            let run: f32 = placed[*first..*end].iter().map(|p| p.advance).sum();
            width = width.max(if end > first {
                run - style.letter_spacing
            } else {
                0.0
            });
            if *first > 0 && placed[*first - 1].ch == '\n' {
                gaps += style.paragraph_spacing;
            }
        }
        let measure = TextMeasure {
            width,
            height: lines.len() as f32 * self.line_height(style) + gaps,
            line_count: lines.len(),
        };
        let mut measured = locked(&self.measured);
        if measured.len() >= MEASURES {
            measured.clear();
        }
        measured.insert(key, measure);
        measure
    }

    fn line_height(&self, style: &TextStyle) -> f32 {
        style.line_box().unwrap_or_else(|| {
            let (ascent, descent) = self.metrics(key_of(style, None));
            ascent + descent
        })
    }

    fn unit_advance(&self, style: &TextStyle) -> f32 {
        self.advance(key_of(style, None), '0', None)
    }

    fn solid_uv(&self, _: &TextStyle) -> [f32; 4] {
        self.solid
    }

    fn coverage_atlas(&self) -> Option<Arc<FontAtlas>> {
        Some(Arc::clone(&self.atlas))
    }

    fn color_atlas(&self) -> Option<Arc<ColorAtlas>> {
        None
    }

    fn fallbacks(&self, _: &str) -> Vec<String> {
        Vec::new()
    }

    fn set_fallbacks(&self, _: &str, _: &[String]) {}

    fn register_font(&self, _: &str, _: Arc<dyn Font>) {}

    fn begin_frame(&self) {}

    fn shape_count(&self) -> u64 {
        0
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Every printable character 6 wide and 10 tall at 10 points.
    pub(crate) fn engine() -> PageText {
        let glyphs = ALWAYS
            .map(|ch| Glyph {
                ch,
                advance: 6.0,
                left: 0.0,
                top: -8.0,
                w: if ch == ' ' { 0.0 } else { 6.0 },
                h: 10.0,
                uv: [0.0, 0.0, 0.5, 1.0],
            })
            .collect();
        let sheet = Sheet {
            width: 2,
            height: 1,
            solid: [0.5, 0.0, 1.0, 1.0],
            faces: vec![Drawn {
                face: FaceKey {
                    mono: true,
                    italic: false,
                    weight: 400,
                    size: 1000,
                },
                ascent: 8.0,
                descent: 2.0,
                glyphs,
                kerns: vec![('A', 'V', -1.0)],
            }],
        };
        PageText::new(sheet, vec![255, 255]).unwrap()
    }

    pub(crate) fn mono() -> TextStyle {
        TextStyle {
            family: "IBM Plex Mono".into(),
            size: 10.0,
            ..TextStyle::default()
        }
    }

    fn lines(text: &str, width: f32) -> Vec<String> {
        let layout = engine().layout(text, &mono(), &[], width);
        layout
            .lines
            .iter()
            .map(|l| text[l.start..l.end].to_owned())
            .collect()
    }

    #[test]
    fn lines_break_at_spaces_then_inside_long_words() {
        assert_eq!(lines("one two three", 48.0), ["one two", "three"]);
        assert_eq!(lines("abcdefgh", 24.0), ["abcd", "efgh"]);
        assert_eq!(lines("a\n\nb", f32::INFINITY), ["a", "", "b"]);
        assert_eq!(lines("", 10.0), [""]);
        // Exactly full is not over-full.
        assert_eq!(lines("one two", 42.0), ["one two"]);
    }

    #[test]
    fn measure_agrees_with_layout() {
        let (engine, style) = (engine(), mono());
        for text in ["one two three", "", "a\nbb", "AVAV"] {
            for width in [f32::INFINITY, 30.0] {
                let (m, l) = (
                    engine.measure(text, &style, &[], width),
                    engine.layout(text, &style, &[], width),
                );
                assert_eq!(
                    (m.width, m.height, m.line_count),
                    (l.width, l.height, l.lines.len())
                );
            }
        }
        assert_eq!(engine.measure("AV", &style, &[], f32::INFINITY).width, 11.0);
        // Text is laid out at the width it measured, so it has to fit it.
        let spaced = TextStyle {
            letter_spacing: 0.8,
            ..mono()
        };
        let width = engine.measure("step 01", &spaced, &[], f32::INFINITY).width;
        assert_eq!(engine.layout("step 01", &spaced, &[], width).lines.len(), 1);
    }

    #[test]
    fn a_size_that_was_not_drawn_is_scaled_from_the_nearest() {
        let style = TextStyle {
            size: 20.0,
            ..mono()
        };
        assert_eq!(
            engine().measure("ab", &style, &[], f32::INFINITY).width,
            24.0
        );
    }

    #[test]
    fn a_recording_lists_faces_characters_and_pairs() {
        let engine = PageText::recording();
        let _ = engine.layout(
            "Tö",
            &TextStyle {
                family: "IBM Plex Sans".into(),
                ..mono()
            },
            &[],
            100.0,
        );
        let asks = engine.asks();
        assert_eq!(asks.len(), 1);
        assert!(asks[0].chars.contains('ö') && asks[0].chars.contains('~'));
        assert_eq!(asks[0].pairs, ["Tö"]);
    }

    #[test]
    fn a_posed_text_shows_other_glyphs_once() {
        let engine = engine();
        engine.pose("new", Vec::new());
        assert!(engine.layout("new", &mono(), &[], 100.0).glyphs.is_empty());
        assert_eq!(engine.layout("new", &mono(), &[], 100.0).glyphs.len(), 3);
    }
}
