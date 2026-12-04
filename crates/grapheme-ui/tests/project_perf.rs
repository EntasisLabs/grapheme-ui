//! Projection cost for a feed of rows.
//!
//! Same shape as grapheme's `view_eval_perf`: a header, a text field, and one
//! `Row { Text, Button }` per post. Times [`GraphemeSurface::sync`] (snapshot)
//! and [`GraphemeSurface::invoke_action`] (click, which snapshots again and
//! projects). Median of 5. Release only:
//!
//! ```text
//! cargo test -p grapheme-ui --test project_perf --release -- --ignored --nocapture
//! ```

use std::time::Instant;

use grapheme_ui::{GraphemeSurface, install};
use rndr_core::{App, Layout};

fn feed_source(rows: usize) -> String {
    let mut posts = String::new();
    for i in 0..rows {
        if i > 0 {
            posts.push(',');
        }
        posts.push_str(&format!(r#"{{id:"p{i}",title:"Post {i}",likes:{i}}}"#));
    }
    format!(
        r#"
struct Post {{ id: String title: String likes: Int }}
enum FeedStatus {{ idle, pending, ready, failed }}
state Feed {{
  status: FeedStatus = ready
  posts: [Post] = [{posts}]
  failure: String = ""
  likes_total: Int = 0
  query: String = ""
}}
mutation Like($id: String) on Feed {{
  apply {{ likes_total: $likes_total + 1 }}
}}
mutation Search($value: String) on Feed {{
  apply {{ query: $value }}
}}
mutation LoadFeed on Feed {{
  apply {{ status: "ready" }}
}}
view FeedView on Feed {{
  Column(gap: 8) {{
    header: Text("Feed ({{$likes_total}} likes)")
    search: TextField(value: $query, placeholder: "Search posts", label: "Search") {{
      on change: Search
    }}
    if $status == "idle" {{
      Button(label: "Load feed") {{ on click: LoadFeed }}
    }}
    if $status == "pending" {{
      Text("Loading…")
    }}
    if $status == "failed" {{
      Text($failure)
    }}
    if $status == "ready" {{
      for $post in $posts key $post.id {{
        Row(gap: 4) {{
          Text($post.title)
          like: Button(label: "Like") {{ on click: Like(id: $post.id) }}
        }}
      }}
    }}
  }}
}}
glyph FeedApp on Feed {{
  expose LoadFeed, Like, Search
  FeedView
}}
"#
    )
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[samples.len() / 2]
}

fn time_feed(rows: usize) -> (f64, f64, usize) {
    let source = feed_source(rows);
    let mut app = App::new();
    install(&mut app);
    let parent = app.world_mut().spawn((Layout::column(),));
    let mut surface = GraphemeSurface::mount(app.world_mut(), parent, &source, Some("FeedApp"))
        .unwrap_or_else(|err| panic!("mount {rows} rows: {err}"));
    // Warm the worker, the allocator, and the mounted snapshot stamp.
    surface.sync(app.world_mut()).unwrap();
    let nodes = surface.snapshot().unwrap().tree.len();

    let mut snapshots = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        surface.sync(app.world_mut()).unwrap();
        let elapsed = start.elapsed().as_secs_f64() * 1_000.0;
        let snap = surface.snapshot().unwrap();
        assert_eq!(snap.tree.len(), nodes);
        std::hint::black_box(snap.revision);
        snapshots.push(elapsed);
    }

    let mut clicks = Vec::new();
    for _ in 0..5 {
        let id = surface
            .actions()
            .iter()
            .find(|action| action.target == "Like" && action.event == "click")
            .expect("like action")
            .id
            .clone();
        let start = Instant::now();
        surface.invoke_action(app.world_mut(), &id).unwrap();
        let elapsed = start.elapsed().as_secs_f64() * 1_000.0;
        let snap = surface.snapshot().unwrap();
        assert_eq!(snap.tree.len(), nodes);
        std::hint::black_box(snap.revision);
        clicks.push(elapsed);
    }

    (median(snapshots), median(clicks), nodes)
}

#[test]
#[ignore = "release bench: cargo test -p grapheme-ui --test project_perf --release -- --ignored --nocapture"]
fn bench_feed_rows() {
    for rows in [100, 500, 1_000] {
        let (snapshot_ms, click_ms, nodes) = time_feed(rows);
        eprintln!(
            "feed rows={rows} nodes={nodes} snapshot_ms={snapshot_ms:.3} click_ms={click_ms:.3}"
        );
        let expected = 3 + rows * 3;
        assert_eq!(nodes, expected, "feed of {rows} rows");
    }
}
