//! Long-lived guest sessions: how cost and memory move over thousands of
//! actions, not one tree.
//!
//! Each workload runs through [`Shell::new`] on the guest path, the same as
//! `grapheme-ui run`, with headless layout every frame. Every `step` ops it
//! prints one line:
//!
//! - `ms_op`: mean wall time per op over the last step;
//! - `strings` / `intern_bytes`: the session string table
//!   (`StringInterner::len` / `heap_bytes`), which every snapshot shares;
//! - `estimate`: what the `intern_bytes` budget measures today, the realized
//!   tree's key, role, element, prop-name and string-prop lengths;
//! - `nodes`: realized tree size;
//! - `live_kib`: heap still allocated by the process, from a counting allocator.
//!
//! Release only. `LONG_LIVED_SCALE` multiplies every op count (default 1):
//!
//! ```text
//! cargo test -p grapheme-ui --test long_lived --release -- --ignored --nocapture --test-threads=1
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use grapheme_ui::shell::Shell;
use grapheme_ui::testing::Harness;

struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LIVE.fetch_add(
            new_size as isize - layout.size() as isize,
            Ordering::Relaxed,
        );
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

const COUNTER: &str = include_str!("../../../examples/counter/counter.gr");
const FEED_VIEW: &str = include_str!("../../../examples/feed-view.gr");

fn scale() -> usize {
    std::env::var("LONG_LIVED_SCALE")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1)
}

fn feed_source(rows: usize) -> String {
    let posts: Vec<String> = (0..rows)
        .map(|i| format!(r#"{{ id: "p{i}", title: "Post {i}", likes: {i} }}"#))
        .collect();
    FEED_VIEW
        .replace("status: FeedStatus = idle", "status: FeedStatus = ready")
        .replace(
            "posts: [Post] = []",
            &format!("posts: [Post] = [{}]", posts.join(", ")),
        )
}

struct Sample {
    strings: usize,
    intern_bytes: usize,
    estimate: usize,
    nodes: usize,
}

fn sample(harness: &mut Harness) -> Sample {
    harness
        .with_surface(|surface, _| {
            let tree = &surface.snapshot().expect("snapshot").tree;
            let mut estimate = 0usize;
            for node in tree.nodes() {
                estimate += node.key(tree).len();
                estimate += node.role(tree).map_or(0, str::len);
                estimate += node.prim(tree).map_or(0, str::len);
                for (name, value) in node.props.iter() {
                    estimate += tree.resolve(name).len();
                    estimate += value.as_str(tree).map_or(0, str::len);
                }
            }
            Sample {
                strings: tree.interner().len(),
                intern_bytes: tree.interner().heap_bytes(),
                estimate,
                nodes: tree.len(),
            }
        })
        .expect("surface")
}

/// Run `op` `total` times, printing a line every `step` ops.
fn run(
    workload: &str,
    harness: &mut Harness,
    total: usize,
    step: usize,
    mut op: impl FnMut(&mut Harness, usize),
) {
    let print = |harness: &mut Harness, done: usize, ms_op: f64| {
        let s = sample(harness);
        let live_kib = LIVE.load(Ordering::Relaxed) / 1024;
        eprintln!(
            "{workload} ops={done} ms_op={ms_op:.3} strings={} intern_bytes={} estimate={} nodes={} live_kib={live_kib}",
            s.strings, s.intern_bytes, s.estimate, s.nodes
        );
    };
    print(harness, 0, 0.0);
    let mut done = 0;
    while done < total {
        let n = step.min(total - done);
        let start = Instant::now();
        for i in 0..n {
            op(harness, done + i);
        }
        let ms_op = start.elapsed().as_secs_f64() * 1_000.0 / n as f64;
        done += n;
        print(harness, done, ms_op);
    }
}

#[test]
#[ignore = "release bench: cargo test -p grapheme-ui --test long_lived --release -- --ignored --nocapture"]
fn counter_clicks() {
    let mut harness =
        Harness::mount_shell(Shell::new(), COUNTER, None, Some("CounterApp")).unwrap();
    run(
        "counter_clicks",
        &mut harness,
        5_000 * scale(),
        500 * scale(),
        |h, _| {
            h.click("/increment").unwrap();
        },
    );
}

/// The same clicks on a plain `GraphemeSurface`: no guest action log, budgets
/// or manifest. The gap to `counter_clicks` is the guest path's cost.
#[test]
#[ignore = "release bench: cargo test -p grapheme-ui --test long_lived --release -- --ignored --nocapture"]
fn counter_clicks_plain_surface() {
    let mut harness = Harness::mount(COUNTER, Some("CounterApp")).unwrap();
    run(
        "counter_clicks_plain",
        &mut harness,
        5_000 * scale(),
        500 * scale(),
        |h, _| {
            h.click("/increment").unwrap();
        },
    );
}

#[test]
#[ignore = "release bench: cargo test -p grapheme-ui --test long_lived --release -- --ignored --nocapture"]
fn typing_a_long_query() {
    let mut harness =
        Harness::mount_shell(Shell::new(), &feed_source(20), None, Some("FeedApp")).unwrap();
    harness.type_into("/search", "a").unwrap();
    run(
        "typing",
        &mut harness,
        2_000 * scale(),
        200 * scale(),
        |h, i| {
            let ch = char::from(b'a' + (i % 26) as u8);
            h.type_text(&ch.to_string()).unwrap();
        },
    );
}

#[test]
#[ignore = "release bench: cargo test -p grapheme-ui --test long_lived --release -- --ignored --nocapture"]
fn liking_a_large_feed() {
    let mut harness =
        Harness::mount_shell(Shell::new(), &feed_source(500), None, Some("FeedApp")).unwrap();
    run(
        "feed_likes",
        &mut harness,
        1_000 * scale(),
        100 * scale(),
        |h, i| {
            h.click(&format!("/p{}/0/like", i % 50)).unwrap();
        },
    );
}

#[test]
#[ignore = "release bench: cargo test -p grapheme-ui --test long_lived --release -- --ignored --nocapture"]
fn reloading_in_dev() {
    let mut harness =
        Harness::mount_shell(Shell::new(), COUNTER, None, Some("CounterApp")).unwrap();
    run(
        "dev_reloads",
        &mut harness,
        200 * scale(),
        20 * scale(),
        |h, i| {
            let source = COUNTER.replace("Count: ", &format!("Count {i}: "));
            let report = h.save(&source).unwrap();
            assert!(report.applied, "{report:?}");
        },
    );
}

/// `feed_likes` on a plain `GraphemeSurface`, to separate the guest action
/// log from the session's own growth.
#[test]
#[ignore = "release bench: cargo test -p grapheme-ui --test long_lived --release -- --ignored --nocapture"]
fn liking_a_large_feed_plain_surface() {
    let mut harness = Harness::mount(&feed_source(500), Some("FeedApp")).unwrap();
    run(
        "feed_likes_plain",
        &mut harness,
        300 * scale(),
        100 * scale(),
        |h, i| {
            h.click(&format!("/p{}/0/like", i % 50)).unwrap();
        },
    );
}
