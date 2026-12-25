#[test]
fn system_theme_repaints_existing_drawings_and_tables_in_two_windows() {
    use serde_json::json;
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let root = temp.path();
    fs::create_dir_all("output").unwrap();
    let sample = |id: &str, title: &str| {
        json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное","areas":[],"notes":[{
                "id":id,"title":title,"type":"canvas","board":{"version":2,"elements":[
                    {"type":"rect","x":0,"y":0,"w":150,"h":96,"lineWidth":9,
                     "stroke":"#d4d4d4","label":"По теме"},
                    {"type":"rect","x":0,"y":130,"w":150,"h":96,"lineWidth":9,
                     "stroke":"#d4d4d4","fixedStroke":true,"label":"Задан явно"},
                    {"type":"table","name":title,"x":190,"y":0,"w":340,"h":226,
                     "rows":4,"cols":3,"headerRows":[0],
                     "cells":{"A1":"План","B1":"Итого","A2":"12","B2":"=A2*2"}}
                ]}
            }]
        }}})
    };
    let first = sample("first", "Расписание");
    let second = sample("second", "Подготовка");
    fs::write(root.join("library.json"), first.to_string()).unwrap();
    let other = root.join("second.json");
    fs::write(&other, second.to_string()).unwrap();
    assert_eq!(launch(root, "display-two-windows"), first);
    assert_eq!(fs::read_to_string(other).unwrap(), second.to_string());
    assert!(!root.join("interface-theme.json").exists());
}
