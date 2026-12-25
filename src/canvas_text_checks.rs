async fn board_text(h:WindowRef,cx:&mut AsyncApp){
    let center=h.update(cx,|v,_,cx|v.editors.current.as_ref().unwrap().read(cx).check_surface().center()).unwrap();
    press(h,cx,"b");
    click(h,cx,f32::from(center.x)-180.,f32::from(center.y)+132.);
    let ed=h.update(cx,|v,_,cx|v.editors.current.as_ref().unwrap().read(cx).check_rich().expect("active rich text")).unwrap();
    let type_in=|s:&str,cx:&mut AsyncApp|{
        h.update(cx,|_,w,cx|ed.update(cx,|v,cx|{assert!(v.focus.is_focused(w));v.replace_text_in_range(None,s,w,cx)})).unwrap();
        draw(h,cx);
    };
    type_in("Проверить сборку",cx);
    press(h,cx,"enter");
    press(h,cx,"ctrl-b");
    type_in("Обновить макет",cx);
    assert_eq!(editor_doc(h,cx)[0]["board"]["elements"][1]["body"][1]["runs"][0]["bold"],true);
    press(h,cx,"ctrl-z");
    assert_ne!(editor_doc(h,cx)[0]["board"]["elements"][1]["body"][1]["runs"][0]["text"],"Обновить макет");
    press(h,cx,"ctrl-y");
    capture(h,cx,"canvas-rich").await;
    press(h,cx,"escape");
    draw(h,cx);
    let boxes=h.update(cx,|v,_,cx|v.editors.current.as_ref().unwrap().read(cx).check_boxes()).unwrap();
    assert_eq!(boxes.len(),2);
    let before=editor_doc(h,cx);
    click(h,cx,boxes[0].x.into(),boxes[0].y.into());
    let done=editor_doc(h,cx);
    assert_eq!(done[0]["board"]["elements"][1]["body"][0]["taskState"],"done");
    press(h,cx,"ctrl-z");assert_eq!(editor_doc(h,cx),before);
    press(h,cx,"ctrl-y");assert_eq!(editor_doc(h,cx),done);
    capture(h,cx,"canvas-checks").await;
    // Feed the decoded file through the same insertion path as the file picker.
    let bytes=videron_map::canvas_exchange::export(&done[0]["board"]).unwrap();
    let imported=videron_map::canvas_exchange::import(&bytes).unwrap();
    h.update(cx,|v,_,cx|v.editors.current.as_ref().unwrap().update(cx,|ed,cx|ed.scene_loaded(imported,cx))).unwrap();
    draw(h,cx);
    let with_copy=editor_doc(h,cx);
    let elements=with_copy[0]["board"]["elements"].as_array().unwrap();
    assert_eq!(elements.len(),4);
    assert_ne!(elements[0]["id"],elements[2]["id"]);
    press(h,cx,"ctrl-z");
    assert_eq!(editor_doc(h,cx),done,"single undo removes the entire imported scene");
}