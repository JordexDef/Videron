use super::*;
use serde_json::json;

fn note(local: Value, remote: Value) -> (Text, Text, Comparison) {
    summarize(
        &Conflict {
            key: "note:abc".to_string(),
            local: Some(local),
            remote: Some(remote),
        },
        [&Value::Null; 2],
    )
}

#[test]
fn only_positive_modified_timestamps_are_presented_on_the_corresponding_sides() {
    let (_, _, view) = note(
        json!({"modified":1713505500000i64,"title":"Удалено"}),
        json!({"modified":1713505575000i64}),
    );
    assert_eq!(view.modified_ms, [Some(1713505500000), Some(1713505575000)]);
    assert_eq!(view.deleted, [false, false]);
    for invalid in [
        json!({"created":100}),
        json!({"modified":0}),
        json!({"modified":-1}),
        json!({"modified":"do not display"}),
        json!({"modified":u64::MAX}),
    ] {
        let c = Conflict {
            key: "note:a".into(),
            local: Some(invalid),
            remote: None,
        };
        let (_, _, view) = summarize(&c, [&Value::Null; 2]);
        assert_eq!(view.modified_ms, [None, None]);
        assert_eq!(view.deleted, [false, true]);
    }
}

#[test]
fn protected_note_hides_both_sides_including_legacy_fallbacks() {
    for mut secured in [
        json!({"sealed":{}}),
        json!({"vault":{}}),
        json!({"locked":true}),
        json!({"password":"secret"}),
    ] {
        secured["title"] = json!("secret");
        secured["body"] = json!([{"type":"paragraph","runs":[{"text":"secret"}]}]);
        let open = json!({"title":"secret", "plain":"secret","dataText":"secret"});
        for view in [
            note(secured.clone(), open.clone()),
            note(open.clone(), secured.clone()),
        ] {
            assert!(view.2.rows.is_empty());
            assert!(!format!("{view:?}").contains("secret"));
        }
    }
}

#[test]
fn private_blocks_urls_and_file_contents_do_not_enter_the_ui() {
    let version = |token: &str| {
        json!({
            "title":"Team","plain":token,
            "body":[
                {"type":"credentials","entries":[{"login":token,"password":token,"resource":token}]},
                {"type":"attachment","name":format!("{token}/budget.xls"),"data":token},
                {"type":"image","alt":"photo","src":token},
                {"type":"paragraph","runs":[{"text":"plan","href":token,"folderPath":token},{"text":token,"folderPath":token}]},
                {"type":"drawing","board":{"elements":[
                    {"type":"text","body":[{"type":"credentials","text":token}]},
                    {"type":"text","vault":true,"text":token},
                    {"type":"image","src":token}
                ]}}
            ]
        })
    };
    let view = note(version("secret-left"), version("secret-right"));
    assert!(!format!("{view:?}").contains("secret"));
    let labels: Vec<_> = view.2.rows.iter().map(|r| r.label).collect();
    assert!(labels.contains(&"Учётные данные отличаются"));
    assert!(labels.contains(&"Содержимое файла отличается"));
    assert!(labels.contains(&"Содержимое скрыто"));
}

#[test]
fn drawing_table_shows_address_and_formula_without_evaluating_it() {
    let version = |formula: &str| {
        json!({"body":[
            {"type":"drawing","board":{"elements":[
                {"id":"fixed","type":"rectangle","label":"ok"},
                {"id":"t","type":"table","name":"Sale","cells":{"A1":"50","B3":formula}}
            ]}}
        ]})
    };
    let (_, _, view) = note(version("=SUM(A1:A5)"), version("=SUM(A1:A7)"));
    assert_eq!(view.rows.len(), 1);
    let cell = &view.rows[0];
    assert_eq!(cell.label, "Ячейка");
    assert_eq!(cell.at, "1.2 · B3");
    assert_eq!(cell.sides[1].text, "=SUM(A1:A7)");
    assert_eq!(
        &cell.sides[0].text[cell.sides[0].mark.clone().unwrap()],
        "5"
    );
}

#[test]
fn changed_scalar_in_long_unicode_data_keeps_context_and_line_number() {
    let version = |insert: &str| json!({"dataText":format!("{}\n{}\n{}", "📌".repeat(20000),insert,"слово".repeat(20000))});
    let (_, _, view) = note(version("ю"), version("🎉"));
    let row = &view.rows[0];
    assert_eq!(row.at, "#2");
    let right = &row.sides[1];
    assert!(right.text.chars().count() < 100);
    assert_eq!(&right.text[right.mark.clone().unwrap()], "🎉");
}

#[test]
fn inserted_block_keeps_the_following_text_aligned_and_task_state_visible() {
    let same = json!({"type":"paragraph","runs":[{"text":"keep"}]});
    let task = |s: &str| json!({"type":"paragraph","runs":[{"text":"send"}],"taskState":s});
    let (_, _, view) = note(
        json!({"body":[same,task("done")]}),
        json!({"body":[{"type":"quote","text":"new"},same,task("cancelled")]}),
    );
    assert_eq!(view.rows.len(), 2);
    assert_eq!(view.rows[0].sides[0].text, "Нет в этой версии");
    assert_eq!(view.rows[1].label, "Статус задачи");
    assert_eq!(view.rows[1].sides[1].text, "Отменено");
}

#[test]
fn large_table_is_capped_and_untrusted_cell_keys_are_not_displayed() {
    let mut cells = serde_json::Map::new();
    cells.insert("!private".to_owned(), json!("sensitive"));
    for row in 1..=1000 {
        cells.insert(format!("A{row}"), json!(row));
    }
    let (_, _, view) = note(
        json!({"board":{"elements":[{"type":"table","cells":cells}]}}),
        json!({"board":{"elements":[]}}),
    );
    assert_eq!(view.rows.len(), LIMIT);
    assert!(view.more);
    let text = format!("{view:?}");
    assert!(!text.contains("private") && !text.contains("sensitive"));
}

fn marked(row: &Difference, i: usize) -> &str {
    let side = &row.sides[i];
    &side.text[side.mark.clone().unwrap()]
}

#[test]
fn distant_csv_changes_are_independent_and_metadata_survives_the_row_budget() {
    let make = |n: usize, amount: &str, header: bool| {
        let mut data = "n,cost\r\n".to_owned();
        for index in 0..n {
            data.push_str(&format!("{index},{amount}\r\n"));
            data.push_str(&"Бумага 📄,105\r\n".repeat(900));
        }
        json!({"type":"data","dataLanguage":if header{"csv"}else{"tsv"},"dataText":data,"dataHasHeader":header})
    };
    for count in [8, 48] {
        let d = note(make(count, "720", false), make(count, "840", true)).2;
        assert_eq!(d.more, count > LIMIT);
        assert_eq!(d.rows.len(), (count + 2).min(LIMIT));
        for (i, row) in d.rows[..d.rows.len() - 2].iter().enumerate() {
            assert_eq!(row.at, format!("#{}", 2 + 901 * i));
            assert_eq!(row.sides[0].text, format!("{i},720"));
            assert_eq!(marked(row, 0), "720");
            assert_eq!(marked(row, 1), "840");
            assert!(row.sides.iter().all(|s| s.text.chars().count() < 100));
        }
        assert_eq!(d.rows[d.rows.len() - 2].label, "Формат данных");
        let header = d.rows.last().unwrap();
        assert_eq!(header.label, "Первая строка — заголовки");
        assert_eq!(header.sides[0].text, "Нет");
        assert_eq!(header.sides[1].text, "Да");
    }
}

#[test]
fn rich_words_across_runs_insertions_and_line_numbers_follow_both_versions() {
    let text =
        |a: &str, b: &str| json!({"body":[{"type":"paragraph","runs":[{"text":a},{"text":b}]}]});
    let view = note(
        text("Цена 12 ", "за 🎈, доставка завтра"),
        text("Цена 14 за ", "🎈, доставка сегодня"),
    )
    .2;
    assert_eq!(view.rows.len(), 2);
    assert_eq!(marked(&view.rows[0], 0), "12");
    assert_eq!(marked(&view.rows[0], 1), "14");
    assert_eq!(marked(&view.rows[1], 1), "сегодня");

    let edit = |s: &str| json!({"body":[{"type":"code","text":s,"language":"python"}]});
    let d = note(edit("a\nb\nc\nx = 10"), edit("a\n🪶\nb\nc\nx = 12")).2;
    assert_eq!(d.rows.len(), 2);
    assert_eq!(marked(&d.rows[0], 0), "│");
    assert_eq!(d.rows[1].at, "1 · #4 / #5");
    assert_eq!(marked(&d.rows[1], 1), "12");
}

#[test]
fn divider_and_typed_replacements_preserve_which_side_has_the_block() {
    let a = json!({"body":[{"type":"divider"},{"type":"heading","text":"Тираж"}]});
    let b = json!({"body":[{"type":"code","text":"N = 100"},{"type":"heading","text":"Тираж"}]});
    let d = note(a, b).2;
    assert_eq!(d.rows[0].label, "Тип блока");
    assert_eq!(d.rows[1].label, "Разделитель");
    assert_eq!(d.rows[1].sides[1].text, "Нет в этой версии");
    assert_eq!(d.rows[2].label, "Код");
    assert_eq!(d.rows[2].sides[0].text, "Нет в этой версии");
}

#[test]
fn insertion_is_not_a_layer_move_and_reordered_cells_match_their_original_table() {
    let sheet = |f: &str| json!({"type":"table","id":"sheet","name":"Sale","cells":{"B3":f}});
    let header = json!({"type":"text","id":"header","text":"План"});
    let box1 = json!({"type":"rect","id":"card","label":"Новое"});
    let a = json!({"type":"canvas","board":{"elements":[header,sheet("=1+2")]}});
    let b = json!({"type":"canvas","board":{"elements":[box1,header,sheet("=1+2")]}});
    let d = note(a.clone(), b).2;
    assert!(!d.rows.iter().any(|r| r.label == "Порядок слоёв изменён"));
    assert_eq!(d.rows[0].sides[0].text, "Нет в этой версии");
    let b = json!({"type":"canvas","board":{"elements":[sheet("=1+3"),header]}});
    let d = note(a, b).2;
    assert_eq!(d.rows.len(), 2);
    assert_eq!(d.rows[0].label, "Порядок слоёв изменён");
    assert_eq!(d.rows[1].at, "2 / 1 · B3");
    assert_eq!(marked(&d.rows[1], 1), "3");
    #[cfg(feature = "desktop")]
    {
        let pictures = &d.previews[0];
        let right = pictures.drawings[1].as_ref().unwrap();
        let crate::legacy_content::Kind::Table(t) = &right.items[0].kind else {
            panic!("expected a table");
        };
        assert_eq!(t.cell(2, 1).text, "=1+3", "formula must remain literal");
    }
}

#[test]
fn map_properties_are_allowlisted_and_hidden_targets_never_supply_link_titles() {
    let space = json!({"notes":[{"id":"visible","title":"Обложка"},{"id":"locked","sealed":{},"title":"secret"}],
        "areas":[{"id":"a","name":"Архив"},{"id":"b","name":"Печать"}]});
    let conflict = Conflict {
        key: "note:n".into(),
        local: Some(
            json!({"id":"n","title":"Лист","tags":["red"],"links":["visible"],"pinned":true,"x":1,"y":1,
            "areaId":"a","mapGroupId":"g1","appearance":{"shape":"circle","color":"#fefefe","extension":"secret"}}),
        ),
        remote: Some(
            json!({"id":"n","title":"Лист","tags":["green"],"links":["locked"],"pinned":true,"x":31,"y":12,
            "areaId":"b","mapGroupId":"g2","appearance":{"shape":"square","color":"#ff0000","icon":"secret"},
            "mapMetric":{"sourceId":"secret","range":"B2:D8","goal":100},"mapExcerpt":{"key":"secret"}}),
        ),
    };
    let d = summarize(&conflict, [&space; 2]).2;
    let labels = d.rows.iter().map(|r| r.label).collect::<Vec<_>>();
    for label in [
        "Папка или сетка",
        "Группа",
        "Положение и размер",
        "Теги",
        "Связи",
        "Цвет заметки",
        "Форма",
        "Диапазон графика",
        "Закреплённый фрагмент",
    ] {
        assert!(labels.contains(&label), "{labels:?}");
    }
    let text = format!("{d:?}");
    assert!(text.contains("Обложка") && text.contains("Архив") && text.contains("green"));
    assert!(!text.contains("secret") && !text.contains("locked"));
}

#[test]
#[cfg(feature = "desktop")]
fn tasks_require_valid_metadata_and_an_open_idea_in_the_matching_revision() {
    let task = |id: &str, weight: usize, status: &str, result: &str| {
        json!({"id":"child","agentTask":{
        "rootId":id,"key":"todo","weight":weight,"status":status,"result":result,"other":"secret"}} )
    };
    let a = json!({"notes":[{"id":"a","title":"Тираж"}]});
    let mut b = json!({"notes":[{"id":"b","title":"Доставка"}]});
    let mut c = Conflict {
        key: "note:child".into(),
        local: Some(task("a", 1, "working", "готовим")),
        remote: Some(task("b", 3, "done", "отправили")),
    };
    let d = summarize(&c, [&a, &b]).2;
    assert_eq!(
        d.rows.iter().map(|r| r.label).collect::<Vec<_>>(),
        ["Статус задачи", "Идея", "Оценка трудоёмкости", "Результат"]
    );
    assert_eq!(d.rows[1].sides[1].text, "Доставка");
    assert!(!format!("{d:?}").contains("secret"));

    b["notes"][0]["sealed"] = json!({});
    let d = summarize(&c, [&a, &b]).2;
    for forbidden in ["Доставка", "Тираж", "готовим", "отправили"] {
        assert!(!format!("{d:?}").contains(forbidden));
    }
    c.local.as_mut().unwrap()["agentTask"]["password"] = json!(null);
    let d = summarize(&c, [&a, &a]).2;
    assert!(!format!("{d:?}").contains("готовим"));
}

#[test]
#[cfg(feature = "desktop")]
fn preview_does_not_expose_hidden_or_cached_text_and_rejects_external_images() {
    let input = |secret: bool| {
        json!({"type":"canvas","board":{"elements":[
            {"id":"p","type":"text","text":"secret-cache","body":[{"type":"paragraph",
               "runs":[{"text":if secret{"b"}else{"a"}},{"text":"secret-url","href":"secret-url"}]}]}
        ]}})
    };
    let a = input(false);
    let mut b = input(true);
    let d = note(a.clone(), b.clone()).2;
    let scene = &d.previews[0].drawings[1].as_ref().unwrap();
    assert_eq!(scene.items[0].label, "b");
    b["board"]["elements"][0]["body"][0]["runs"][0]["vault"] = json!({});
    let d = note(a, b).2;
    assert!(d.previews.is_empty());
    assert_eq!(d.rows[0].label, "Содержимое скрыто");

    let img = |src: &str| json!({"body":[{"type":"image","src":src,"alt":"Фото"}]});
    let d = note(img("file:///secret"), img("https://secret")).2;
    assert!(d.previews.is_empty());
    assert!(!format!("{d:?}").contains("secret"));
    assert!(d.rows.iter().any(|r| r.label == "Изображение недоступно"));
}
