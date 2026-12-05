use guest_panel::{boot, guest_root, rejection};

#[test]
fn the_host_mounts_the_panel_and_shows_the_refused_script() {
    let mut app = boot();
    app.update();
    let text = rejection(app.world());
    assert!(text.contains("help:"), "{text}");
    assert!(
        text.contains("Spinner") || text.contains("allowed components"),
        "{text}"
    );
    assert!(app.world().is_alive(guest_root(app.world())));
}
