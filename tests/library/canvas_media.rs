#[test]
fn canvas_media_batches_and_folder_click_drag_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[{
            "id":"album","title":"Материалы","type":"canvas","x":0,"y":0,
            "board":{"version":2,"elements":[]}
        }]
    }}});
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let dir = root.path();
        fs::write(dir.join("library.json"), library.to_string()).unwrap();
        for (name, width, height, color) in [
            ("one", 960, 480, [70u8, 100, 152]),
            ("two", 380, 760, [90, 154, 124]),
            ("three", 96, 48, [230, 178, 92]),
        ] {
            let image = image::RgbImage::from_fn(width, height, |x, y| {
                let t = (x * 39 / width + y * 12 / height) as u8;
                image::Rgb(color.map(|c| c.saturating_add(t)))
            });
            image.save(dir.join(format!("{name}.png"))).unwrap();
        }
        let saved = launch(dir, &format!("canvas-media-{theme}"));
        let elements = saved["spaces"]["personal"]["notes"][0]["board"]["elements"]
            .as_array()
            .unwrap();
        assert_eq!(elements.len(), 4);
        for el in &elements[..3] {
            assert!(
                el["src"]
                    .as_str()
                    .unwrap()
                    .starts_with("data:image/png;base64,")
            );
        }
        assert_eq!(elements[3]["text"], "Исходники");
        assert!(
            elements[3]["folderPath"]
                .as_str()
                .unwrap()
                .ends_with("Исходники")
        );
    }
}
