use super::*;
use base64::prelude::*;

fn pixel(image: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    image.get_pixel(x, y).0
}

fn preview(objects: &[Value], images: &HashMap<String, &str>) -> image::RgbaImage {
    let png = render(objects, Some("#fefdfc"), images, &|| false).unwrap();
    let result = image::load_from_memory_with_format(&png, ImageFormat::Png)
        .unwrap()
        .to_rgba8();
    assert_eq!(result.dimensions(), (960, 640));
    result
}

#[test]
fn fits_rotated_objects_in_back_to_front_order() {
    let objects = [
        json!({"type":"rect","x":-280,"y":50,"w":120,"h":60,"fill":"#2255aa"}),
        json!({"type":"ellipse","x":-280,"y":50,"w":120,"h":60,"angle":90,"fill":"#bb4433"}),
    ];
    let img = preview(&objects, &HashMap::new());
    assert_eq!(pixel(&img, 0, 0), [254, 253, 252, 255]);
    assert_eq!(pixel(&img, 350, 320), [34, 85, 170, 255]);
    assert_eq!(pixel(&img, 480, 320), [187, 68, 51, 255]);
    assert_eq!(pixel(&img, 480, 190), [187, 68, 51, 255]);
}

#[test]
fn uses_note_wide_results_in_cells_and_charts_without_recalculation() {
    let objects = [
        json!({"id":"t","type":"table","rows":2,"cols":1,"cells":{
            "A1":{"formula":"=Other!A1","value":42},
            "A2":{"formula":"=Other!B1","value":"=1+1"}
        }}),
        json!({"type":"chart","range":"A1","tableId":"t","x":500,"w":300,"h":200,"chartType":"bar"}),
    ];
    let drawing = project(&objects, None, &|| false).unwrap();
    let Kind::Table(table) = &drawing.items[0].kind else {
        panic!()
    };
    assert_eq!(table.cell(0, 0).text, "42");
    assert_eq!(table.cell(1, 0).text, "=1+1");
    let Kind::Chart(chart) = &drawing.items[1].kind else {
        panic!()
    };
    assert_eq!(chart.series[0].1, [Some(42.)]);
    let img = preview(&objects, &HashMap::new());
    assert!(img.pixels().any(|p| p.0 == [0x4b, 0x58, 0x77, 255]));
}

#[test]
fn renders_connectors_hatched_shapes_and_pressure_strokes() {
    let objects = [
        json!({"type":"diamond","rounded":true,"w":120,"h":80,"fillStyle":"cross-hatch","fill":"#ff0000"}),
        json!({"type":"arrow","x":120,"w":160,"h":80,"lineWidth":4,"points":[[0,0],[0.5,1],[1,0]],"smoothPoints":[1],"stroke":"#00ff00"}),
        json!({"type":"pen","y":100,"w":280,"h":30,"points":[[0,0],[0.5,1],[1,0]],"strokeProfile":"freehand","pressures":[0,0.5,1],"stroke":"#0000ff"}),
    ];
    let img = preview(&objects, &HashMap::new());
    for ink in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
        assert!(img.pixels().any(|p| p.0 == ink));
    }
}

#[test]
fn only_numbered_raster_pixels_are_used() {
    let objects =
        [json!({"type":"image","image":"Image 1","src":"file:///private.png","w":80,"h":80})];
    let mut tile = Pixmap::new(1, 1).unwrap();
    tile.fill(color(0x10c040));
    let url = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(tile.encode_png().unwrap())
    );
    let images = HashMap::from([("Image 1".into(), url.as_str())]);
    assert_eq!(
        pixel(&preview(&objects, &images), 480, 320),
        [16, 192, 64, 255]
    );
    let bad = HashMap::from([("Image 1".into(), "data:image/svg+xml;base64,PHN2Zy8+")]);
    assert_eq!(
        render(&objects, None, &bad, &|| false),
        render(&objects, None, &HashMap::new(), &|| false)
    );
}

#[test]
fn rejects_cancelled_or_pathological_geometry() {
    let shape = json!({"type":"ellipse"});
    assert!(render(&[shape], None, &HashMap::new(), &|| true).is_none());
    let line = json!({"type":"line","strokeStyle":"dotted","w":4096,
        "points":(0..200).map(|i| [i%2,0]).collect::<Vec<_>>()});
    assert!(render(&[line], None, &HashMap::new(), &|| false).is_none());
}

#[test]
fn oversized_images_keep_the_label_and_skip_pixel_allocation() {
    let objects = [json!({"type":"image","image":"Image 1"})];
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0x3b]);
    let src = format!("data:image/gif;base64,{}", BASE64_STANDARD.encode(gif));
    let bad = HashMap::from([("Image 1".into(), src.as_str())]);
    assert_eq!(
        render(&objects, None, &bad, &|| false),
        render(&objects, None, &HashMap::new(), &|| false)
    );
    let webp = b"RIFF\x28\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\0\0\0\0\0\0VP8 \x0a\0\0\0\0\0\0\x9d\x01\x2a\xff\x3f\xff\x3f";
    assert_eq!(webp_frame(webp), Some((16383, 16383)));
    assert!(webp_frame(&webp[..webp.len() - 1]).is_none());
}

#[cfg(windows)]
#[test]
fn paints_multilingual_text_with_only_its_display_label() {
    let frame = |text: &str| json!({"type":"text","angle":12,"w":360,"h":60,"text":text,"stroke":"#086084"});
    let plain = preview(&[frame("Пример Label")], &HashMap::new());
    assert!(plain.pixels().any(|p| p.0 == [8, 96, 132, 255]));
    let link = preview(
        &[frame("Пример [Label](<https://example.com>)")],
        &HashMap::new(),
    );
    assert_eq!(plain.as_raw(), link.as_raw());
}
