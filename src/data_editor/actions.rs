use super::*;

pub(super) const LINES: [(Operation, &str); 5] = [
    (Operation::Ascending, "Сортировать по возрастанию"),
    (Operation::Descending, "Сортировать по убыванию"),
    (Operation::Unique, "Удалить дубликаты строк"),
    (Operation::NonEmpty, "Удалить пустые строки"),
    (Operation::Trim, "Обрезать пробелы по краям"),
];

pub(super) struct ResultEdit {
    pub change: data_ops::Change,
    pub import: Option<String>,
    pub language: Option<String>,
    pub select: bool,
    pub preserve: bool,
    pub message: StatusText,
}
impl Pane {
    pub(super) fn work(
        &mut self,
        label: &'static str,
        run: impl FnOnce(Buffer, &AtomicBool) -> Result<Option<ResultEdit>, &'static str>
        + Send
        + 'static,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.status = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let snapshot = self.buffer.clone();
        let epoch = session::epoch(cx);
        let work = cx.background_spawn(async move { run(snapshot, &flag) });
        let guard = cancel.clone();
        let task = cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |v, cx| {
                if guard.load(Ordering::Acquire)
                    || !session::valid(epoch, cx)
                    || v.job
                        .as_ref()
                        .is_none_or(|j| !Arc::ptr_eq(&j.cancel, &guard))
                {
                    return;
                }
                v.job = None;
                match result {
                    Ok(Some(r)) => {
                        let start = r.change.range.start;
                        let end = start + r.change.text.len();
                        let mut after = if r.select {
                            Selection {
                                anchor: start,
                                head: end,
                            }
                        } else {
                            Selection::at(end)
                        };
                        if r.preserve {
                            let mut local = v
                                .selection
                                .head
                                .saturating_sub(start)
                                .min(r.change.text.len());
                            while !r.change.text.is_char_boundary(local) {
                                local -= 1;
                            }
                            after = Selection::at(start + local);
                        }
                        let import = r.import;
                        if import.is_some() {
                            after = Selection::at(start);
                        }
                        if v.apply(r.change.range, r.change.text, r.language, after, cx) {
                            if let Some(name) = import.filter(|name| !name.is_empty()) {
                                v.proposed_title = Some((String::new(), name));
                            }
                            v.status = Some(r.message);
                        }
                    }
                    Ok(None) => v.status = Some("Без изменений".into()),
                    Err(e) => v.status = Some(e.into()),
                }
                cx.notify();
            });
        });
        self.job = Some(Running {
            label,
            cancel,
            _task: task,
        });
        cx.notify();
    }
    pub(super) fn transform(&mut self, operation: Operation, cx: &mut Context<Self>) {
        let range = self.selection.range();
        let select = !range.is_empty();
        self.work(
            "Обработка строк…",
            move |buffer, cancel| {
                let text = buffer.text();
                Ok(
                    data_ops::transform(&text, range, operation, cancel)?.map(|change| {
                        let message = match operation {
                            Operation::Unique | Operation::NonEmpty => {
                                let count = |s: &str| {
                                    memchr::memchr2_iter(b'\r', b'\n', s.as_bytes())
                                        .filter(|&i| i == 0 || &s.as_bytes()[i - 1..=i] != b"\r\n")
                                        .count()
                                        + usize::from(!s.is_empty() && !s.ends_with(['\r', '\n']))
                                };
                                StatusText::Count(
                                    "Удалено строк: {count}",
                                    count(&text[change.range.clone()])
                                        .saturating_sub(count(&change.text)),
                                )
                            }
                            Operation::Trim => "Пробелы по краям убраны".into(),
                            _ => "Строки отсортированы".into(),
                        };
                        ResultEdit {
                            import: None,
                            change,
                            language: None,
                            select,
                            preserve: !select,
                            message,
                        }
                    }),
                )
            },
            cx,
        )
    }
    pub(super) fn pick(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let epoch = session::epoch(cx);
        let choose = cx.prompt_for_paths(PathPromptOptions {
            directories: false,
            files: true,
            multiple: false,
            prompt: Some(crate::tr("Вставить файл")),
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let task = cx.spawn(async move |view, cx| {
            let result = choose.await;
            let _ = view.update(cx, |v, cx| {
                if flag.load(Ordering::Acquire) || !session::valid(epoch, cx) {
                    return;
                }
                v.job = None;
                match result {
                    Ok(Ok(Some(mut files))) => {
                        if let Some(path) = files.pop() {
                            v.file(path, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => v.status = Some("Не удалось выбрать файл".into()),
                }
                cx.notify();
            });
        });
        self.job = Some(Running {
            label: "Выбор файла…",
            cancel,
            _task: task,
        });
        cx.notify();
    }
    pub(super) fn file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let range = self.selection.range();
        let name = if self.buffer.is_empty() {
            path.file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.contains(['\n', '\r']))
                .unwrap_or_default()
                .chars()
                .take(500)
                .collect()
        } else {
            String::new()
        };
        let format = if self.buffer.is_empty() {
            data_ops::guess_format(&path).map(String::from)
        } else {
            None
        };
        self.work(
            "Чтение файла…",
            move |_, cancel| {
                let text = data_ops::read_file(&path, cancel)?;
                Ok(Some(ResultEdit {
                    import: Some(name),
                    change: data_ops::Change { range, text },
                    language: format,
                    select: false,
                    preserve: false,
                    message: "Файл вставлен".into(),
                }))
            },
            cx,
        );
    }
}
