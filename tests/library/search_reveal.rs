// Keep the journal entirely editable to exercise virtual rows. A drawing
// needs the other scroll container, so give it a separate note.
fn search_reveal_body(body: &mut [serde_json::Value]) {
    use serde_json::json;
    body[38] = json!({"type":"paragraph","runs":[
        {"text":"В полдень пересекли эква"},{"text":"тор","italic":true},{"text":"."}
    ]});
    // The opening bracket occupies the first line.
    let rows = (2..=191)
        .map(|n| {
            let instrument = if n == 163 {
                "гидрофон"
            } else {
                "эхолот"
            };
            format!(r#"  {{"строка":{n},"прибор":"{instrument}"}}"#)
        })
        .collect::<Vec<_>>();
    body[65] = json!({"type":"code","language":"json","text":format!("[\n{}\n]",rows.join(",\n"))});
}

fn search_reveal_drawing() -> serde_json::Value {
    use serde_json::json;
    let mut body: Vec<_> = (1..=40)
        .map(|i| json!({"type":"paragraph","runs":[{"text":format!("Промеры на участке {i}")}]}))
        .collect();
    body.push(
        json!({"type":"drawing","presentation":"drawing","board":{"version":2,"elements":[
            {"id":"start","type":"rect","x":0,"y":0,"w":240,"h":110,"label":"Устье реки"},
            {"id":"caption","type":"rect","x":80,"y":2400,"w":240,"h":110,"label":"Южный фарватер"}
        ]}}),
    );
    body.push(json!({"type":"paragraph","runs":[{"text":"Конец схемы"}]}));
    json!({"id":"diagram","title":"Схема промеров","x":15,"y":126,"modified":12,
           "bodyVersion":1,"body":body})
}
