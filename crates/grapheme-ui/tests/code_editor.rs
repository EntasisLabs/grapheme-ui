//! Headless integration tests for the upgraded native `CodeEditor` widget:
//! multiline `Buffer` + `Editor`, synced `Gutter` line numbers, live syntax
//! `Spans`, caret preservation on round-trip edits, language switching,
//! `Ctrl/Cmd+Enter` `on submit` routing, and live theme updates.

use grapheme_ui::testing::Harness;
use rndr_core::{
    Buffer, Editor, Entity, Focus, Gutter, Input, KeyEvent, Label, Modifiers, NamedKey, Spans,
    children_of, platform_of,
};

const EDITOR_APP: &str = r##"
state Doc {
  source: String = "state App {\n  count: Int = 0\n}"
  language: String = "grapheme"
  runs: Int = 0
}

mutation SetSource($value: String) on Doc {
  apply { source: $value }
}

mutation Run on Doc {
  apply { runs: $runs + 1 }
}

mutation LoadJson on Doc {
  apply {
    language: "json",
    source: "{\"name\": \"grapheme\"}"
  }
}

view Main on Doc {
  Column {
    status: Text("lang={$language} runs={$runs}")
    load_json: Button(label: "Load JSON") { on click: LoadJson }
    editor: CodeEditor(
      value: $source,
      language: $language,
      placeholder: "Write code...",
      label: "Source editor"
    ) {
      on change: SetSource
      on submit: Run
    }
  }
}

glyph EditorApp on Doc {
  expose SetSource
  expose Run
  expose LoadJson
  Main
}
"##;

fn editor_parts(harness: &mut Harness) -> (Entity, Entity) {
    harness
        .with_surface(|surface, world| {
            let root = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/editor"))
                .expect("editor root node")
                .entity;
            let children = children_of(world, root);
            let gutter = children
                .iter()
                .copied()
                .find(|&e| world.has::<Gutter>(e))
                .expect("CodeEditor must spawn a Gutter sibling");
            let body = children
                .iter()
                .copied()
                .find(|&e| world.has::<Editor>(e))
                .expect("CodeEditor must spawn an Editor body");
            (gutter, body)
        })
        .expect("inspect editor parts")
}

#[test]
fn code_editor_multiline_typing_updates_state_gutter_and_spans() {
    let mut harness = Harness::mount(EDITOR_APP, Some("EditorApp")).expect("mount");
    let (gutter, body) = editor_parts(&mut harness);

    let (initial_buf, initial_spans, initial_gutter) = harness
        .with_surface(|_, world| {
            (
                world.get::<Buffer>(body).expect("Buffer").text(),
                world.get::<Spans>(body).expect("Spans").runs.len(),
                world.get::<Label>(gutter).expect("gutter").text.clone(),
            )
        })
        .expect("initial state");

    assert_eq!(initial_buf, "state App {\n  count: Int = 0\n}");
    assert!(
        initial_spans > 0,
        "initial Grapheme code should have syntax spans"
    );
    assert_eq!(
        initial_gutter.lines().count(),
        3,
        "gutter={initial_gutter:?}"
    );

    // Type a new line into the editor and verify state, gutter, and spans update.
    harness
        .type_into("/editor", "\nview Main")
        .expect("type multiline into editor");

    let (updated_buf, updated_spans, updated_gutter) = harness
        .with_surface(|_, world| {
            (
                world.get::<Buffer>(body).expect("Buffer").text(),
                world.get::<Spans>(body).expect("Spans").runs.len(),
                world.get::<Label>(gutter).expect("gutter").text.clone(),
            )
        })
        .expect("updated state");

    assert_eq!(updated_buf, "state App {\n  count: Int = 0\n}\nview Main");
    assert_eq!(
        updated_gutter.lines().count(),
        4,
        "gutter should advance to 4 lines: {updated_gutter:?}"
    );
    assert!(
        updated_spans > initial_spans,
        "typing `view Main` should add syntax spans ({updated_spans} vs {initial_spans})"
    );
}

#[test]
fn code_editor_round_trip_edit_preserves_mid_buffer_caret() {
    let mut harness = Harness::mount(EDITOR_APP, Some("EditorApp")).expect("mount");
    let (_gutter, body) = editor_parts(&mut harness);

    // Focus the editor body and place caret at byte 5 (right after "state").
    harness.focus_node("/editor").expect("focus editor");
    harness
        .with_surface(|_, world| {
            let buf = world.get_mut::<Buffer>(body).expect("Buffer");
            buf.caret = 5;
            buf.anchor = 5;
        })
        .expect("set mid-buffer caret");

    // Type a character at byte 5; on change feeds the new string back via update_code_editor.
    harness.type_text("_").expect("type at mid-buffer");

    let (text, caret) = harness
        .with_surface(|_, world| {
            let buf = world.get::<Buffer>(body).expect("Buffer");
            (buf.text(), buf.caret)
        })
        .expect("read buffer after edit");

    assert!(text.starts_with("state_ App"), "text={text:?}");
    assert_eq!(
        caret, 6,
        "caret must stay at byte 6 after round-trip sync instead of jumping to end"
    );
}

#[test]
fn code_editor_switches_document_and_language_externally() {
    let mut harness = Harness::mount(EDITOR_APP, Some("EditorApp")).expect("mount");

    // Edit the first document to populate rndr_core's undo history.
    harness
        .type_into("/editor", "\n// extra line")
        .expect("edit before switch");

    harness.click("/load_json").expect("click Load JSON");
    let (gutter, body) = editor_parts(&mut harness);

    let (text, gutter_text, span_count) = harness
        .with_surface(|_, world| {
            (
                world.get::<Buffer>(body).expect("Buffer").text(),
                world.get::<Label>(gutter).expect("gutter").text.clone(),
                world.get::<Spans>(body).expect("Spans").runs.len(),
            )
        })
        .expect("inspect after switch");

    assert_eq!(text, "{\"name\": \"grapheme\"}");
    assert_eq!(gutter_text.lines().count(), 1, "gutter={gutter_text:?}");
    assert!(
        span_count > 0,
        "switching language to json should produce JSON syntax spans"
    );

    // Triggering Undo after switching documents must not panic or replay prior-file edits.
    harness.focus_node("/editor").expect("focus editor");
    harness
        .with_surface(|_, world| {
            let platform = platform_of(world);
            let mut mods = Modifiers::new();
            if platform.primary_is_super() {
                mods.super_key = true;
            } else {
                mods.ctrl = true;
            }
            let input = world.resource_mut::<Input>().expect("Input");
            input.keys.clear();
            input.push_key(KeyEvent::character('z', mods), platform);
        })
        .expect("queue undo");
    harness.settle().expect("settle after undo");

    let after_undo = harness
        .with_surface(|_, world| world.get::<Buffer>(body).expect("Buffer").text())
        .expect("buffer after undo");
    assert_eq!(after_undo, "{\"name\": \"grapheme\"}");
}

fn status_text(harness: &mut Harness) -> String {
    harness
        .with_surface(|surface, world| {
            let entity = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/status"))
                .expect("status node")
                .entity;
            world
                .get::<Label>(entity)
                .expect("status label")
                .text
                .clone()
        })
        .expect("read status")
}

#[test]
fn code_editor_ctrl_and_cmd_enter_fire_on_submit_without_inserting_newline() {
    let mut harness = Harness::mount(EDITOR_APP, Some("EditorApp")).expect("mount");
    let (_gutter, body) = editor_parts(&mut harness);

    harness.focus_node("/editor").expect("focus editor");
    let (focused, before) = harness
        .with_surface(|_, world| {
            (
                world.resource::<Focus>().and_then(|f| f.entity),
                world.get::<Buffer>(body).expect("Buffer").text(),
            )
        })
        .expect("focus check");
    assert_eq!(focused, Some(body));

    // Send Ctrl+Enter
    harness
        .with_surface(|_, world| {
            let platform = platform_of(world);
            let mut mods = Modifiers::new();
            mods.ctrl = true;
            let input = world.resource_mut::<Input>().expect("Input");
            input.keys.clear();
            input.push_key(KeyEvent::named(NamedKey::Enter, mods), platform);
        })
        .expect("queue Ctrl+Enter");
    harness.settle().expect("settle after Ctrl+Enter");

    assert!(
        status_text(&mut harness).contains("runs=1"),
        "Ctrl+Enter must invoke on submit"
    );
    let after_ctrl = harness
        .with_surface(|_, world| world.get::<Buffer>(body).expect("Buffer").text())
        .expect("buffer after Ctrl+Enter");
    assert_eq!(after_ctrl, before, "Ctrl+Enter must not insert a newline");

    // Send Cmd+Enter (Super+Enter)
    harness
        .with_surface(|_, world| {
            let platform = platform_of(world);
            let mut mods = Modifiers::new();
            mods.super_key = true;
            let input = world.resource_mut::<Input>().expect("Input");
            input.keys.clear();
            input.push_key(KeyEvent::named(NamedKey::Enter, mods), platform);
        })
        .expect("queue Cmd+Enter");
    harness.settle().expect("settle after Cmd+Enter");

    assert!(
        status_text(&mut harness).contains("runs=2"),
        "Cmd+Enter must invoke on submit"
    );
}

#[test]
fn code_editor_updates_syntax_and_gutter_colors_on_theme_change() {
    let mut harness = Harness::mount(EDITOR_APP, Some("EditorApp")).expect("mount");
    let (gutter, body) = editor_parts(&mut harness);

    harness.force_theme(false).expect("light theme");
    let light_bg = harness.fill_rgba("/editor").expect("light bg");
    let (light_gutter, light_span) = harness
        .with_surface(|_, world| {
            (
                world.get::<Label>(gutter).expect("gutter").color,
                world.get::<Spans>(body).expect("spans").runs[0].color,
            )
        })
        .expect("light colors");

    harness.force_theme(true).expect("dark theme");
    let dark_bg = harness.fill_rgba("/editor").expect("dark bg");
    let (dark_gutter, dark_span) = harness
        .with_surface(|_, world| {
            (
                world.get::<Label>(gutter).expect("gutter").color,
                world.get::<Spans>(body).expect("spans").runs[0].color,
            )
        })
        .expect("dark colors");

    assert_ne!(light_bg, dark_bg, "editor background should follow theme");
    assert!(
        dark_bg[0] < 0.3 && light_bg[0] > 0.7,
        "dark_bg={dark_bg:?} light_bg={light_bg:?}"
    );
    assert_ne!(light_gutter, dark_gutter, "gutter ink should follow theme");
    assert_ne!(light_span, dark_span, "syntax spans should follow theme");
}

#[test]
fn code_editor_example_switches_files_persists_edits_and_runs_on_submit() {
    let source = include_str!("../../../examples/code-editor.gr");
    let mut harness = Harness::mount_in(
        source,
        Some("CodeEditorApp"),
        rndr_core::Viewport::new(1200.0, 820.0),
    )
    .expect("mount example");
    let (_gutter, body) = editor_parts(&mut harness);

    // Edit main.gr
    harness
        .type_into("/editor", "\n// edited")
        .expect("type into main.gr");
    let edited_main = harness
        .with_surface(|_, world| world.get::<Buffer>(body).expect("Buffer").text())
        .expect("read edited main.gr");
    assert!(
        edited_main.contains("// edited"),
        "edited_main={edited_main:?}"
    );

    // Switch to theme.json and verify buffer swaps to JSON
    harness.click("/file_theme").expect("open theme.json");
    let (_gutter, body) = editor_parts(&mut harness);
    let theme_buf = harness
        .with_surface(|_, world| world.get::<Buffer>(body).expect("Buffer").text())
        .expect("read theme.json");
    assert!(theme_buf.contains("\"atelier\""), "theme_buf={theme_buf:?}");

    // Switch back to main.gr and verify our edit persisted
    harness.click("/file_main").expect("reopen main.gr");
    let (_gutter, body) = editor_parts(&mut harness);
    let restored_main = harness
        .with_surface(|_, world| world.get::<Buffer>(body).expect("Buffer").text())
        .expect("read restored main.gr");
    assert_eq!(restored_main, edited_main);

    // Submit with Ctrl+Enter and verify output panel updates
    harness.focus_node("/editor").expect("focus editor");
    harness
        .with_surface(|_, world| {
            let platform = platform_of(world);
            let mut mods = Modifiers::new();
            mods.ctrl = true;
            let input = world.resource_mut::<Input>().expect("Input");
            input.keys.clear();
            input.push_key(KeyEvent::named(NamedKey::Enter, mods), platform);
        })
        .expect("queue Ctrl+Enter");
    harness.settle().expect("settle after submit");

    let output = harness
        .with_surface(|surface, world| {
            let entity = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/output_text"))
                .expect("output_text node")
                .entity;
            world
                .get::<Label>(entity)
                .expect("output label")
                .text
                .clone()
        })
        .expect("read output_text");
    assert!(output.contains("Checked main.gr"), "output={output:?}");
}
