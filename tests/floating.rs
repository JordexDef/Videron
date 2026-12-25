use videron_map::{
    floating::{Panel, TITLE},
    p,
};

#[test]
fn default_panel_leaves_room_for_the_parent_map() {
    let panel = Panel::place(p(1220., 692.), None);
    assert_eq!(panel.origin, p(444., 16.));
    assert_eq!(panel.size, p(760., 580.));
    assert_eq!(panel.body_size(), p(760., 580. - TITLE));
    assert_eq!(
        panel.body_center() - panel.body_size() * 0.5,
        panel.origin + p(0., TITLE)
    );
}

#[test]
fn detaching_a_tab_uses_the_same_placement_as_dragging_its_title() {
    let space = p(1000., 600.);
    let pointer = p(218., 96.);
    let panel = Panel::under_pointer(space, pointer);
    assert_eq!(panel.size, p(720., 504.));
    assert_eq!(panel.origin + p(100., TITLE / 2.), pointer);
    assert_eq!(Panel::place(space, Some(panel.origin)), panel);
    assert_eq!(
        Panel::under_pointer(space, space).origin,
        space - panel.size
    );
    assert_eq!(Panel::under_pointer(space, p(3., 1.)).origin, p(0., 0.));
}

#[test]
fn moving_or_resizing_keeps_the_panel_inside_the_map() {
    let space = p(690., 400.);
    let panel = Panel::place(space, Some(p(-100., 500.)));
    assert_eq!(panel.size, p(560., 360.));
    assert_eq!(panel.origin, p(0., 40.));
    let narrow = Panel::place(p(450., 310.), Some(panel.origin));
    assert_eq!(narrow.origin, p(0., 0.));
    assert_eq!(narrow.size, p(450., 310.));
    assert_eq!(Panel::place(space, Some(panel.origin)), panel);
}

#[test]
fn collapsed_viewport_has_no_negative_body_or_invalid_center() {
    let panel = Panel::place(p(200., 20.), None);
    assert_eq!(panel.body_size(), p(200., 0.));
    assert_eq!(panel.body_center(), p(100., 20.));
    let minimized = Panel::place(p(0., -40.), None);
    assert_eq!(minimized.size, p(0., 0.));
    assert_eq!(minimized.body_center(), p(0., 0.));
}
