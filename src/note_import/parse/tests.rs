use super::*;
use base64::prelude::*;
use serde_json::json;

fn doc(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
        image: None,
        attachment: None,
    }
}
const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIW2P4//8/AwAI/AL+XDhNWQAAAABJRU5ErkJggg==";
fn image(path: &str) -> Source {
    Source {
        path: path.into(),
        text: String::new(),
        image: Some(PNG.into()),
        attachment: None,
    }
}
fn read(files: Vec<Source>) -> Parsed {
    convert(files, &|| false).unwrap()
}

#[test]
fn markdown_keeps_front_matter_editable_and_code_literal() {
    let source = [
        "\u{feff}---",
        "title: \"Field notes\"",
        "tags:",
        " - Hike",
        " - notes/2026",
        " - Hike",
        "author: \"Ada\"",
        "---",
        "# Overview",
        "**Strong** and _emphasis_. #hike #trail",
        "",
        "- [x] Packed",
        "   1) Bring a map",
        "   2. Draw the route",
        "- [ ] Return",
        "- [-] Stop",
        "- [X] Done",
        "",
        "> Cite the [source](https://example.test/info \"Notes\").",
        "",
        "~~~js",
        "// [[Not a link]] #not-a-tag",
        "console.log('kept')",
        "~~~",
        "",
        "Text",
        "====",
        "",
        "***",
        "Subtitle",
        "----",
        "",
        "### Minor",
    ]
    .join("\r\n");
    let parsed = read(vec![
        doc("Hikes/First.MD", &source),
        doc("Not a link.md", ""),
    ]);
    let first = &parsed.notes[0];
    assert!(first.links.is_empty());
    assert_eq!(parsed.unresolved, 0);
    assert_eq!(first.note["title"], "Field notes");
    assert_eq!(first.note["tags"].as_array().unwrap().len(), 3);
    for tag in ["hike", "trail", "notes/2026"] {
        assert!(
            first.note["tags"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t == tag)
        );
    }
    let body = &first.note["body"];
    assert_eq!(body[0]["runs"][0]["text"], "#notes/2026");
    assert_eq!(
        body[1],
        json!({"type":"code","language":"yaml","text":"author: \"Ada\""})
    );
    assert_eq!(body[2]["type"], "heading");
    assert_eq!(
        body[3]["runs"],
        json!([
            {"text":"Strong","bold":true},{"text":" and "},{"text":"emphasis","italic":true},{"text":". #hike #trail"}
        ])
    );
    assert_eq!(body[4]["taskState"], "done");
    assert_eq!(body[5]["listStyle"], "parenthesis");
    assert_eq!(body[5]["indent"], 1);
    assert_eq!(body[6]["listStyle"], "decimal");
    assert_eq!(body[7]["listStyle"], "task");
    assert_eq!(body[8]["taskState"], "cancelled");
    assert_eq!(body[9]["taskState"], "done");
    assert_eq!(body[10]["type"], "quote");
    assert_eq!(body[10]["runs"][1]["href"], "https://example.test/info");
    assert_eq!(body[11]["language"], "javascript");
    assert_eq!(body[12]["type"], "heading");
    assert_eq!(body[13]["type"], "divider");
    assert_eq!(body[14]["type"], "subheading");
    assert_eq!(body[15]["type"], "subheading");
}

#[test]
fn links_resolve_by_exact_root_relative_path_or_unique_normalized_name() {
    let source = [
        "[[Projects/One|First project]]",
        "[[Новая идея]]",
        "[small plan](./Small%20plan.markdown#Tasks)",
        "[numbers](../Figures/source.csv)",
        "[[Same]]",
        "[[Nobody]]",
        "[outside](../../Projects/One.md)",
        "[unsafe](javascript:alert(1))",
        "[round](../Projects/A%20(copy).md)",
        "[[Plan%20draft]]",
        "[[#Here]]",
        "[[Cafe\u{301}]]",
        "[[Projects/One]]",
        "[[Today]]",
        r"\[[Escaped]]",
        "`[[Literal]]`",
    ]
    .join("\n\n");
    let files = vec![
        doc("Journal/Today.md", &source),
        doc("Projects/One.md", ""),
        doc("Projects/Новая идея.md", ""),
        doc("Journal/Small plan.markdown", ""),
        doc("Figures/source.csv", "A,B\r\n1,2\r\n"),
        doc("Projects/A (copy).md", ""),
        doc("Plan%20draft.md", ""),
        doc("Café.md", ""),
        doc("Plan draft.md", ""),
        doc("Desk/Same.md", ""),
        doc("Archived/Same.markdown", ""),
        doc("Escaped.md", ""),
        doc("Literal.md", ""),
        doc(
            "Notes abcdef0123456789abcdef0123456789.TSV",
            "Name\tValue\nA\t1\n",
        ),
    ];
    let parsed = read(files);
    let first = &parsed.notes[0];
    let ids: Vec<&str> = parsed.notes[1..8]
        .iter()
        .map(|n| n.note["id"].as_str().unwrap())
        .collect();
    assert_eq!(first.links, ids);
    assert_eq!(parsed.unresolved, 4);
    let plain = first.note["plain"].as_str().unwrap();
    assert!(plain.starts_with("First project\nНовая идея\nsmall plan\nnumbers"));
    for text in [
        "[[Same]]",
        "[[Nobody]]",
        "[[#Here]]",
        "[unsafe](javascript:alert(1))",
        "[outside](../../Projects/One.md)",
    ] {
        assert!(plain.contains(text))
    }
    assert_eq!(parsed.notes[4].note["dataText"], "A,B\r\n1,2\r\n");
    assert_eq!(parsed.notes[13].note["type"], "data");
    assert_eq!(parsed.notes[13].note["title"], "Notes");
    assert_eq!(parsed.notes[13].note["dataLanguage"], "tsv");
    assert_eq!(parsed.notes[13].note["dataHasHeader"], true);
}

#[test]
fn bundled_images_have_shared_budget_and_external_paths_remain_literal() {
    let parsed = read(vec![
        doc(
            "Journal/Trip.md",
            "Before ![[Postcard.png|100x150]] after\n\n![QR](../_resources/qrcode.png)\n\n![remote](https://example.test/Photo.png)\n\n![[poster.svg]]\n\n![[Embedded]]\n\n<img src=\"file:///etc/hosts\">",
        ),
        doc("Embedded.md", ""),
        image("Assets/Postcard.png"),
        image("_resources/qrcode.png"),
        Source {
            path: "_resources/poster.svg".into(),
            text: String::new(),
            image: Some("data:image/svg+xml;base64,AA==".into()),
            attachment: None,
        },
    ]);
    assert_eq!(parsed.images, 2);
    assert_eq!(parsed.skipped, 2);
    let first = &parsed.notes[0];
    assert_eq!(first.links, [parsed.notes[1].note["id"].as_str().unwrap()]);
    assert_eq!(
        first.note["body"][1],
        json!({"type":"image","alt":"Postcard.png","src":PNG})
    );
    assert_eq!(first.note["body"][3]["alt"], "QR");
    let plain = first.note["plain"].as_str().unwrap();
    assert!(plain.contains("![remote](https://example.test/Photo.png)"));
    assert!(plain.contains("<img src=\"file:///etc/hosts\">"));
}

// Same LZ-String vector as the Go frontend. Includes Cyrillic and an emoji.
const COMPRESSED: &str = "N4IgLgngDgpiBcIYA8DGBDANgSwCYCd0B3EAGhADcZ8BnbAewDsEAmcmTGAWxkbBoQBtUHgQga6LlE5lw0OIjAows5AgCMABnIQNAVnJE8YABYaW2kCZjYA5iZXwAzG3DKxgIhBArCCBBEEBCIAAEPoBiIF6AvCCA0iABgDwbgBX7IAC+ALoJQA=";

#[test]
fn obsidian_scenes_preserve_outer_markdown_and_resolve_local_files() {
    let text = format!(
        "---\nexcalidraw-plugin: parsed\n---\nBefore\n%%\n# Excalidraw Data\n## Text Elements\nGenerated text ^sample\n## Drawing\n```compressed-json\n{}\n\n{}\n```\n%%\nAfter",
        &COMPRESSED[..60],
        &COMPRESSED[60..]
    );
    let scene = json!({"type":"excalidraw","version":2,"elements":[
        {"id":"photo","type":"image","fileId":"fixture","width":60,"height":80,"x":1,"y":1},
        {"type":"embeddable"}
    ]});
    let linked = format!(
        "# Excalidraw Data\n## Embedded Files\nfixture: [[Attachments/photo.png]]\n## Drawing\n```json\n{scene}\n```\n%%"
    );
    let linked = linked.replace('\n', "\r\n");
    let parsed = read(vec![
        doc("A.md", &text),
        doc("B.excalidraw.markdown", &linked),
        image("Attachments/photo.png"),
        doc("Broken.excalidraw", "???"),
    ]);
    let a = &parsed.notes[0].note;
    assert_eq!(a["body"][2]["type"], "drawing");
    assert_eq!(
        a["body"][2]["board"]["elements"][0]["text"],
        "Тест сцены 🎨"
    );
    assert!(
        a["plain"]
            .as_str()
            .unwrap()
            .ends_with("Before\nТест сцены 🎨\nAfter")
    );
    let b = &parsed.notes[1].note;
    assert_eq!(b["title"], "B");
    assert_eq!(b["body"][0]["board"]["elements"][0]["src"], PNG);
    assert_eq!(b["body"][2]["type"], "attachment");
    assert_eq!(
        BASE64_STANDARD
            .decode(b["body"][2]["data"].as_str().unwrap())
            .unwrap(),
        linked.as_bytes()
    );
    assert_eq!(parsed.images, 1);
    assert_eq!(parsed.skipped, 2);
    assert_eq!(parsed.notes[2].note["body"][1]["type"], "attachment");
}

#[test]
fn ambiguous_names_never_become_links_and_cancellation_returns_no_notes() {
    let input = vec![
        doc("start.md", "[[same]]"),
        doc("a/Same.md", ""),
        doc("b/SAME.MD", ""),
    ];
    let batch = read(input);
    assert_eq!(batch.unresolved, 1);
    assert!(batch.notes[0].links.is_empty());
    assert!(convert(vec![doc("start.md", "Some text")], &|| true).is_err());
}

#[test]
fn repeated_embeds_share_budget_and_overflow_stays_readable() {
    let files = [image("asset.png")];
    let mut batch = Batch {
        files: &files,
        ids: vec![String::new()],
        docs: Index::default(),
        images: Index::default(),
        attachments: Index::default(),
    };
    batch.images.insert(&files[0].path, 0, false).unwrap();
    let mut budget = Budget::new();
    budget.image_bytes = PNG.len();
    let mut scope = Scope {
        batch: &batch,
        path: "First.md",
        budget: &mut budget,
        cancel: &|| false,
        seen: HashSet::new(),
        links: Vec::new(),
    };
    let raw = "![[asset.png]]";
    let first = markdown::read(&mut scope, raw).unwrap();
    scope.path = "Second.md";
    let second = markdown::read(&mut scope, raw).unwrap();
    assert_eq!(first["body"][0]["type"], "image");
    assert_eq!(second["plain"], raw);
    assert_eq!(budget.images, 1);
    assert_eq!(budget.skipped, 1);
}

#[test]
fn malformed_compressed_scene_keeps_original_and_surrounding_prose() {
    let text = "Before\n## Drawing\n```compressed-json\ntruncated!\n```\nAfter";
    let parsed = read(vec![doc("Drawing.excalidraw.md", text)]);
    let note = &parsed.notes[0].note;
    assert_eq!(parsed.skipped, 1);
    assert_eq!(note["body"][0]["runs"][0]["text"], "Before");
    assert_eq!(note["body"][2]["type"], "attachment");
    assert_eq!(note["body"][3]["runs"][0]["text"], "After");
    assert_eq!(
        BASE64_STANDARD
            .decode(note["body"][2]["data"].as_str().unwrap())
            .unwrap(),
        text.as_bytes()
    );
}

#[test]
fn loose_delimited_files_are_linkable_and_keep_original_names() {
    let items = vec![
        (
            "Guide.md".to_string(),
            b"[numbers](Sales.csv) [[Names.TSV]]".to_vec(),
        ),
        ("Sales.csv".to_string(), b"a,b\r\n1,2".to_vec()),
        ("Names.TSV".to_string(), b"a\tb".to_vec()),
    ];
    let parsed = super::super::files::read(items, &|| false).unwrap();
    let notes = &parsed.notes;
    assert_eq!(parsed.unresolved, 0);
    assert_eq!(
        notes[0].links,
        [
            notes[1].note["id"].as_str().unwrap(),
            notes[2].note["id"].as_str().unwrap()
        ]
    );
    assert_eq!(notes[1].note["title"], "Sales.csv");
    assert_eq!(notes[2].note["title"], "Names.TSV");
    assert_eq!(
        clean_name("Work 0123456789abcdef0123456789abcdef_all"),
        "Work"
    );
    assert_eq!(clean_name("Work 2026"), "Work 2026");
}

#[test]
fn embedded_files_resolve_markdown_and_wiki_paths_and_ignore_code_fences() {
    let elements = ["local", "stale", "only", "url", "clash", "many", "outside"]
        .map(|id| json!({"type":"image","x":1,"y":1,"width":20,"height":24,"id":id,"fileId":id}));
    let source = json!({"type":"excalidraw","version":2,
        "files":{"stale":{"dataURL":"https://example.test/never-fetch.png"}},
        "elements":elements
    });
    let text = format!(
        r#"# Excalidraw Data
## Embedded Files
local : ![picture](<../Assets/local%20name.png> "title")
stale: ![[Assets/local name.png|200]]
~~~
stale: [[B/logo.png]]
only: [[A/logo.png]]
~~~
url: [unsafe](https://example.test/never-fetch.png)
clash: [[A/logo.png]]
clash: [[B/logo.png]]
many: [[logo.png]]
outside: [[../../Assets/local name.png]]
## Drawing
~~~json
{source}
~~~
"#
    );
    let parsed = read(vec![
        doc("Folder/Test.excalidraw.md", &text),
        image("Assets/local name.png"),
        image("A/logo.png"),
        image("B/logo.png"),
    ]);
    assert_eq!(parsed.images, 2);
    assert_eq!(parsed.skipped, 5);
    let body = &parsed.notes[0].note["body"];
    let elements = body[0]["board"]["elements"].as_array().unwrap();
    assert_eq!(elements.len(), 2);
    assert_eq!(elements[0]["id"], "local");
    assert_eq!(elements[1]["id"], "stale");
    assert!(elements.iter().all(|e| e["src"] == PNG));
    assert_eq!(body[2]["type"], "attachment");
    assert!(parsed.notes[0].links.is_empty());
}
