//! Match table-charts.js. Charts are projections of the live workbook, so a
//! formula edit, remapped range or undo cannot leave a stale saved bitmap.
use super::{Table, Value};
use crate::legacy_table::{column, coordinates as address};
use std::collections::HashMap;

#[derive(Default)]
pub struct Chart {
    pub title: String,
    pub message: Option<&'static str>,
    pub labels: Vec<String>,
    pub series: Vec<(String, Vec<Option<f64>>)>,
    pub bars: bool,
}
fn short(s: &str) -> String {
    s.chars().take(64).collect()
}
pub fn project(elements: &[Value], tables: &[Option<Table>]) -> HashMap<usize, Chart> {
    let mut result = HashMap::new();
    if !elements.iter().any(|e| e["type"] == "chart") {
        return result;
    }
    let data: HashMap<_, _> = elements
        .iter()
        .zip(tables)
        .filter_map(|(e, t)| Some((e["id"].as_str()?, t.as_ref()?)))
        .collect();
    let mut budget = 120_000usize;
    for (i, e) in elements
        .iter()
        .enumerate()
        .filter(|(_, e)| e["type"] == "chart")
    {
        let mut chart = Chart {
            bars: e["chartType"] == "bar",
            title: "График".into(),
            ..Default::default()
        };
        let t = e["tableId"].as_str().and_then(|id| data.get(id));
        if let Some(t) = t {
            chart.title = t.name.clone();
            chart.message = chart
                .read(e["range"].as_str().unwrap_or("A1"), t, &mut budget)
                .err();
        } else {
            chart.message = Some("Исходная таблица удалена")
        }
        result.insert(i, chart);
    }
    result
}

impl Chart {
    fn read(&mut self, range: &str, t: &Table, budget: &mut usize) -> Result<(), &'static str> {
        const INVALID: &str = "Исходный диапазон удалён";
        const EMPTY: &str = "В диапазоне нет чисел";
        let (from, to) = range.split_once(':').unwrap_or((range, range));
        let (r1, c1) = address(from).ok_or(INVALID)?;
        let (r2, c2) = address(to).ok_or(INVALID)?;
        let (top, left) = (r1.min(r2), c1.min(c2));
        let (bottom, right) = (r1.max(r2).min(t.rows - 1), c1.max(c2).min(t.cols - 1));
        if top > bottom || left > right {
            return Err(INVALID);
        }
        *budget = budget
            .checked_sub((bottom - top + 1) * (right - left + 1))
            .ok_or("Слишком много данных для графика")?;
        let text = |r, c| {
            let v = t.cell(r, c);
            if v.error { "" } else { v.text.trim() }
        };
        let label = |r, c| !text(r, c).is_empty() && t.cell(r, c).number.is_none();
        let bottom = (top..=bottom)
            .rev()
            .find(|r| (left..=right).any(|c| !text(*r, c).is_empty()))
            .ok_or(EMPTY)?;
        let right = (left..=right)
            .rev()
            .find(|c| (top..=bottom).any(|r| !text(r, *c).is_empty()))
            .ok_or(EMPTY)?;
        let cols = left..=right;
        let category_header = matches!(
            text(top, left).to_lowercase().as_str(),
            "date"
                | "day"
                | "month"
                | "quarter"
                | "year"
                | "week"
                | "period"
                | "category"
                | "name"
                | "дата"
                | "день"
                | "месяц"
                | "квартал"
                | "год"
                | "неделя"
                | "период"
                | "категория"
                | "название"
        );
        let header = t.header_rows.binary_search(&top).is_ok()
            || (bottom > top
                && cols.clone().any(|c| label(top, c))
                && (cols.clone().all(|c| t.cell(top, c).number.is_none())
                    || category_header && cols.clone().any(|c| label(top + 1, c))));
        let rows = (top..=bottom)
            .filter(|r| (*r != top || !header) && t.header_rows.binary_search(r).is_err())
            .collect::<Vec<_>>();
        let category = cols
            .clone()
            .find(|c| t.header_cols.binary_search(c).is_ok())
            .or_else(|| {
                (right > left
                    && (rows.iter().any(|r| label(*r, left))
                        || header && (text(top, left).is_empty() || category_header)))
                    .then_some(left)
            });
        let measures = cols
            .filter(|c| Some(*c) != category && t.header_cols.binary_search(c).is_err())
            .collect::<Vec<_>>();
        // Category and series names are identifiers, not localized tick
        // values. Keep a year such as 2024 intact even in a grouped locale.
        let caption = |r, c| match t.cell(r, c).number {
            Some(0.) => "0".to_owned(),
            Some(n) if n != 0. && !(1e-6..1e21).contains(&n.abs()) => {
                if n.abs() >= 1e21 {
                    format!("{n:e}").replace('e', "e+")
                } else {
                    format!("{n:e}")
                }
            }
            Some(n) => n.to_string(),
            None => short(text(r, c)),
        };
        let name = |c| {
            if header && !text(top, c).is_empty() {
                caption(top, c)
            } else {
                column(c)
            }
        };
        if rows.len() == 1 && measures.len() > 1 {
            let r = rows[0];
            if let Some(c) = category
                && !text(r, c).is_empty()
            {
                self.title = caption(r, c)
            }
            self.labels = measures.iter().map(|c| name(*c)).collect();
            let values = measures
                .iter()
                .map(|c| t.cell(r, *c).number)
                .collect::<Vec<_>>();
            if values.iter().any(Option::is_some) {
                self.series.push((self.title.clone(), values))
            }
        } else {
            self.labels = rows
                .iter()
                .map(|r| {
                    category
                        .filter(|c| !text(*r, *c).is_empty())
                        .map(|c| caption(*r, c))
                        .unwrap_or_else(|| (r + 1).to_string())
                })
                .collect();
            for c in measures {
                let values = rows
                    .iter()
                    .map(|r| t.cell(*r, c).number)
                    .collect::<Vec<_>>();
                if values.iter().any(Option::is_some) {
                    self.series.push((name(c), values))
                }
            }
            if self.series.len() == 1 && header {
                self.title = self.series[0].0.clone()
            }
        }
        if self.series.is_empty() {
            Err(EMPTY)
        } else {
            Ok(())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_table::parse_all;
    use serde_json::json;
    fn chart(table: Value, range: &str) -> Chart {
        let data = [table, json!({"type":"chart","tableId":"t","range":range})];
        project(&data, &parse_all(&data)).remove(&1).unwrap()
    }

    #[test]
    fn explicit_headers_keep_years_as_categories_and_numeric_ranges_keep_first_measure() {
        let mut table = json!({"id":"t","type":"table","rows":8,"cols":5,
        "headerRows":[2],"headerCols":[1],"cells":{
            "B3":"Код","C3":"План","D3":"Факт",
            "B4":"2024","C4":"2","D4":"=C4+2",
            "B5":"2025","C5":"0","D5":"-7"
        }});
        let labeled = chart(table.clone(), "D5:B3");
        assert_eq!(labeled.labels, ["2024", "2025"]);
        assert_eq!(
            labeled.series,
            [
                ("План".to_owned(), vec![Some(2.), Some(0.)]),
                ("Факт".to_owned(), vec![Some(4.), Some(-7.)])
            ]
        );
        let mut single = table.clone();
        single["cells"]["C3"] = "2021".into();
        single["cells"]["D3"] = "=C3+1".into();
        let short_range = chart(single, "B3:D4");
        assert_eq!(short_range.title, "2024");
        assert_eq!(short_range.labels, ["2021", "2022"]);
        table["headerCols"] = json!([]);
        let numeric = chart(table, "B4:D5");
        assert_eq!(numeric.labels, ["4", "5"]);
        assert_eq!(numeric.series.len(), 3);
        assert_eq!(
            numeric.series[0],
            ("B".to_owned(), vec![Some(2024.), Some(2025.)])
        );
    }

    #[test]
    fn chart_distinguishes_zero_gaps_and_removed_sources() {
        let mut table = json!({"id":"t","type":"table","rows":8,"cols":5,
            "cells":{"B2":"0","B4":"=1/0","B5":"7"}});
        let series = chart(table.clone(), "B2:D8");
        assert_eq!(series.labels, ["2", "3", "4", "5"]);
        assert_eq!(series.series.len(), 1);
        assert_eq!(series.series[0].1, [Some(0.), None, None, Some(7.)]);
        table["cells"] = json!({"B4":"=1/0"});
        assert_eq!(
            chart(table.clone(), "B2:D8").message,
            Some("В диапазоне нет чисел")
        );
        assert_eq!(
            chart(table.clone(), "#REF!").message,
            Some("Исходный диапазон удалён")
        );
        assert_eq!(
            chart(table.clone(), "B9:C9").message,
            Some("Исходный диапазон удалён")
        );
        table["id"] = "other".into();
        assert_eq!(
            chart(table, "B2:D8").message,
            Some("Исходная таблица удалена")
        );
    }

    #[test]
    fn header_category_and_formula_updates_in_both_directions() {
        let mut data = vec![
            json!({"id":"t","type":"table","name":"Работы","cells":{
                "A1":"День","B1":"Стоимость","C1":"Итого","A2":"Вторник","B2":"-4","C2":"=ABS(B2)",
                "A3":"Среда","B3":"2","C3":"=SUM(C2,B3)"
            }}),
            json!({"type":"chart","tableId":"t","range":"C3:A1","chartType":"bar"}),
        ];
        let first = project(&data, &parse_all(&data));
        let ch = &first[&1];
        assert_eq!(ch.labels, ["Вторник", "Среда"]);
        assert_eq!(ch.series[1].1, [Some(4.), Some(6.)]);
        assert!(ch.bars);
        data[0]["cells"]["B3"] = "8".into();
        let next = project(&data, &parse_all(&data));
        assert_eq!(next[&1].series[1].1[1], Some(12.));
        data[1]["range"] = "B2:C2".into();
        let flat = project(&data, &parse_all(&data));
        assert_eq!(flat[&1].labels, ["B", "C"]);
        assert_eq!(flat[&1].series[0].1, [Some(-4.), Some(4.)]);
        data[1]["tableId"] = "gone".into();
        assert_eq!(
            project(&data, &parse_all(&data))[&1].message,
            Some("Исходная таблица удалена")
        );
    }
}
