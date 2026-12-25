// Actual window events over an isolated library, including the scrollable tree.
async fn wayfinding(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h,cx,"Личное").await;
    let theme = stage.strip_prefix("wayfinding-").unwrap();
    h.update(cx, |v,w,cx| {
        v.dark = Some(theme=="dark");
        v.focus.focus(w,cx);
        cx.notify();
    }).unwrap();
    draw(h,cx);
    drag(h, cx, (221., 263.), (720., 300.));
    h.update(cx, |v,w,_| {
        assert!(v.explorer.resizing.is_none());
        assert_eq!(v.sidebar(w),MapView::max_tree(w));
    }).unwrap();
    drag(h, cx, (477., 300.), (224., 263.));
    h.update(cx, |v,w,_| assert_eq!(v.sidebar(w),224.)).unwrap();
    let resize = |cx:&mut AsyncApp,key,expected| {
        press(h,cx,key);
        h.update(cx,|v,w,_| {
            assert!(v.explorer.divider_focused(),"divider lost on {key}");
            assert_eq!(v.sidebar(w),expected,"{key}");
        }).unwrap();
    };
    press(h,cx,"ctrl-shift-e");
    press(h,cx,"home");
    resize(cx,"tab",224.);
    resize(cx,"right",240.);
    resize(cx,"shift-right",288.);
    resize(cx,"shift-left",240.);
    resize(cx,"left",224.);
    resize(cx,"end",480.);
    resize(cx,"right",480.);
    resize(cx,"home",200.);
    resize(cx,"left",200.);
    resize(cx,"shift-right",248.);
    press(h,cx,"escape");
    h.update(cx,|v,_,_|assert!(v.explorer.tree_focused(0))).unwrap();
    resize(cx,"shift-tab",248.);
    press(h,cx,"enter");
    press(h,cx,"escape");
    let motion = |cx:&mut AsyncApp,x,y| {
        AnyWindowHandle::from(h).update(cx,|_,w,cx| {
            w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent{
                position:point(px(x),px(y)),..Default::default()
            }),cx)
        }).unwrap();
        draw(h,cx);
    };
    let (screen, camera, note) = h.update(cx, |v,w,_| {
        let scene=v.scene();
        let i=scene.nodes.iter().position(|n|n.id=="plan").unwrap();
        (v.center(w)+scene.camera.screen(scene.nodes[i].pos),scene.camera,i)
    }).unwrap();
    let check_note = |cx:&mut AsyncApp| {
        h.update(cx,|v,_,_|{
            assert_eq!(v.explorer.paired_note(),Some(note));
            assert!(v.explorer.rows.iter().any(|r| r.page==0 && r.note==Some(note) && v.explorer.paired_row(*r)));
            assert_eq!(v.scene().camera,camera);
            assert_eq!(v.scene().count(),0);
            assert!(v.explorer.selection.is_empty());
        }).unwrap();
    };
    let (x,y)=batch_row(h,cx,"plan",false);
    motion(cx,x,y);
    check_note(cx);
    h.update(cx,|v,_,_|assert!(v.label_hits.borrow().hover.is_none())).unwrap();
    filter_snapshot(h,cx,&format!("navigation-pair-{theme}"));
    motion(cx,400.,35.);
    h.update(cx,|v,_,_|assert!(v.explorer.hover.is_none())).unwrap();
    motion(cx,screen.x,screen.y);
    check_note(cx);
    let page = |cx:&mut AsyncApp,id:&str| h.update(cx,|v,_,_|v.maps[FOLDERS..].iter().position(|m|m.id==id).unwrap()).unwrap();
    let top=page(cx,"f0");
    let deep=page(cx,"f6");
    let middle=page(cx,"f2");
    let marker=h.update(cx,|v,w,_|{
        v.center(w)+v.scene().camera.screen(v.maps[v.idx].markers.iter().find(|m|m.target==top).unwrap().pos)
    }).unwrap();
    motion(cx,marker.x,marker.y);
    h.update(cx, |v,_,_|assert_eq!(v.explorer.paired_folder(),Some(top))).unwrap();
    let jump=|cx:&mut AsyncApp,to| {
        h.update(cx, |v,w,cx|v.act(Action::Browse(Browse::Jump(to)),w,cx)).unwrap();
        draw(h,cx);
    };
    let check_page=|cx:&mut AsyncApp,at| {
        draw(h,cx);
        h.update(cx,|v,_,_|{
            assert_eq!(v.idx,FOLDERS+at);
            assert!(v.explorer.ancestors.is_none());
            assert!(v.explorer.hover.is_none());
        }).unwrap();
    };
    jump(cx,deep);
    click_filter(h,cx,"crumb-overflow");
    filter_snapshot(h,cx,&format!("navigation-path-{theme}"));
    click_filter(h,cx,&format!("ancestor-{middle}"));
    check_page(cx,middle);
    press(h,cx,"alt-down");
    h.update(cx, |v,_,_|assert!(v.explorer.ancestors.is_some())).unwrap();
    press(h,cx,"escape");
    check_page(cx,middle);
    jump(cx,deep);
    press(h,cx,"alt-down");
    press(h,cx,"end");
    press(h,cx,"up");
    press(h,cx,"enter");
    let grandparent=page(cx,"f4");
    check_page(cx,grandparent);
    press(h,cx,"ctrl-2");
    let next=page(cx,"f3");
    click_filter(h,cx,&format!("crumb-{next}"));
    check_page(cx,next);
    press(h,cx,"ctrl-3");
    press(h,cx,"alt-down");
    h.update(cx, |v,_,_|assert!(v.explorer.ancestors.is_none())).unwrap();
    press(h,cx,"ctrl-1");
    click_filter(h,cx,"crumb-0");
    check_page(cx,0);
    // Expanding a deep branch must not remap a nested note to an unrelated
    // top-level note that happens to have the same local index.
    let (x,y)=batch_row(h,cx,"deep",false);
    motion(cx,x,y);
    h.update(cx,|v,_,_|{
        assert_eq!(v.explorer.paired_folder(),Some(top));
        assert_eq!(v.explorer.paired_note(),None);
        assert_eq!(v.scene().camera,camera);
    }).unwrap();
}
