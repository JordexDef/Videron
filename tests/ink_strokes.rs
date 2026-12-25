use videron_map::{
    board::{Board, Command, DropAt},
    folders,
    ink::{Ink, InkShape, PenStroke},
    p,
};

fn pen(stroke: PenStroke) -> Ink {
    Ink {
        id: 0,
        origin: p(-100., 30.),
        style: Default::default(),
        shape: InkShape::Pen(stroke),
    }
}

#[test]
fn live_samples_and_snapshots_use_the_same_geometry_until_the_next_write() {
    let mut stroke = PenStroke::default();
    assert_eq!(stroke.runs(p(-1., -1.), p(1., 1.)).count(), 0);
    for i in 0..100_001 {
        stroke.push(p(i as f32, -(i as f32)));
    }
    let snapshot = stroke.clone();
    assert_eq!(snapshot.as_ptr(), stroke.as_ptr());
    stroke.push(p(-250., 75.));
    assert_ne!(snapshot.as_ptr(), stroke.as_ptr());
    assert_eq!(&snapshot[..], &stroke[..100_001]);
    assert_eq!(pen(snapshot).bounds(), (p(-100., -99970.), p(99900., 30.)));
    assert_eq!(pen(stroke).bounds(), (p(-350., -99970.), p(99900., 105.)));
}

#[test]
fn visible_runs_stay_local_across_scales_and_include_crossing_segments() {
    let stroke: PenStroke = (0..100_001).map(|i| p(i as f32, 0.)).collect();
    let item = pen(stroke.clone());
    for zoom in [0.05, 0.25, 1., 4., 8.] {
        let half = 320. / zoom;
        let start = 50_000. - half;
        let end = 50_000. + half;
        let mut runs = stroke.runs(p(start, -10.), p(end, 10.));
        let visible = runs.next().unwrap();
        assert!(runs.next().is_none());
        assert!(visible.first().unwrap().x <= start && visible.last().unwrap().x >= end);
        assert!(visible.len() <= (end - start) as usize + 260);
        assert!(stroke.runs(p(start, 1.), p(end, 10.)).next().is_none());
        let center = item.origin + p(50_000., 0.);
        assert!(item.hit(center + p(0., 4. / zoom), zoom));
        assert!(!item.hit(center + p(0., 2. + 6. / zoom), zoom));
    }
    // Both endpoints are far outside the viewport. The long crossing
    // segment between them straddles the boundary of two sample blocks.
    let sparse: PenStroke = (0..257)
        .map(|i| p(if i <= 128 { -1000. } else { 1000. }, 0.))
        .collect();
    let visible = sparse.runs(p(-2., -2.), p(2., 2.)).next().unwrap();
    assert_eq!(visible[0], p(-1000., 0.));
    assert_eq!(visible[1], p(1000., 0.));
    let item = pen(sparse);
    assert!(item.hit(item.origin, 1.));
}

#[test]
fn separate_visible_runs_do_not_draw_a_shortcut_across_the_map() {
    let stroke: PenStroke = (0..=512)
        .map(|i| match i {
            0 => p(0., -50.),
            512 => p(0., 50.),
            _ => p(3000., 0.),
        })
        .collect();
    let runs = stroke.runs(p(-60., -60.), p(60., 60.)).collect::<Vec<_>>();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0][0], stroke[0]);
    assert_eq!(*runs[1].last().unwrap(), stroke[512]);
    let item = pen(stroke);
    assert!(!item.hit(item.origin, 1.));
    assert!(item.hit(item.origin + p(0., 50.), 1.));
}

#[test]
fn resize_reindexes_every_sample_while_folder_moves_and_undo_share_the_buffer() {
    let original: PenStroke = (0..100_001)
        .map(|i| p(i as f32 * 0.125, (i % 32) as f32))
        .collect();
    let item = pen(original.clone());
    let scaled = item.resized(4, item.origin + p(25_000., 93.), false);
    let InkShape::Pen(samples) = &scaled.shape else {
        panic!()
    };
    assert_eq!(samples.len(), original.len());
    for (&a, &b) in samples.iter().zip(original.iter()) {
        assert_eq!(a, p(2. * b.x, 3. * b.y));
    }
    assert_eq!(
        scaled.bounds(),
        (item.origin, item.origin + p(25_000., 93.))
    );
    assert!(scaled.hit(item.origin + samples[91_000], 4.));
    let mut board = Board::demo();
    let mut maps = folders::demo();
    board.run(&mut maps, 0, Command::Draw(item)).unwrap();
    maps[0].scene.nodes[0].selected = true;
    board.run(&mut maps, 0, Command::Group).unwrap();
    let origin = maps[0].ink[0].origin;
    board
        .run(
            &mut maps,
            0,
            Command::Move {
                target: DropAt::Folder(2),
                leader: None,
            },
        )
        .unwrap();
    for (page, redo) in [(2, false), (0, true), (2, false)] {
        let InkShape::Pen(moved) = &maps[page].ink[0].shape else {
            panic!()
        };
        assert_eq!(moved.as_ptr(), original.as_ptr());
        assert_eq!(maps[page].frames.len(), 1);
        board.history(&mut maps, redo).unwrap();
    }
    assert_eq!(maps[0].ink[0].origin, origin);
}

#[test]
fn preview_can_attach_pressure_without_copying_geometry_or_changing_another_snapshot() {
    use videron_map::stroke::{Pressures, Profile};
    let mut device = Pressures::start(None);
    let mut line = PenStroke::from([p(0., 0.)]);
    device.push(None);
    line.push(p(1., 0.));
    assert!(device.values().is_none());
    assert_eq!(device.profile(), Profile::Freehand);
    let mouse = line.clone();
    device.push(Some(0.25));
    line.push(p(2., 0.));
    device.push(Some(0.75));
    line.push(p(3., 0.));
    device.push(None);
    line.push(p(4., 0.));
    let preview = line.clone().with_profile(device.profile());
    assert_eq!(preview.as_ptr(), line.as_ptr());
    assert_ne!(preview, line);
    assert_eq!(mouse.profile(), &Profile::Freehand);
    assert_eq!(
        preview.profile(),
        &Profile::Recorded([0.25, 0.25, 0.25, 0.75, 0.75].into())
    );
    assert_eq!(preview.len(), device.values().unwrap().len());
    device.push(Some(f32::NAN));
    device.push(Some(-3.));
    device.push(Some(2.));
    assert_eq!(&device.values().unwrap()[5..], &[0.75, 0., 1.]);
    assert_eq!(
        preview.profile(),
        &Profile::Recorded([0.25, 0.25, 0.25, 0.75, 0.75].into())
    );
}
