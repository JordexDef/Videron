//! Shared folder status, history setup and the transition into conflict resolution.
use super::*;

impl MapView {
    pub(super) fn sync_details(&self, store: &Store, p: Palette, cx: &mut Context<Self>) -> Div {
        let watch = &self.io.shared;
        let mut body = div().flex().flex_col().gap_3().child(
            sub(p).truncate().text_ellipsis_middle().child(
                store
                    .path()
                    .parent()
                    .unwrap_or(store.path())
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
        if store.can_start_history() {
            return body.child(heading().child(crate::tr("Включить сверку папки?")))
                .child(sub(p).child(crate::tr("Для этого файла ещё нет истории. Videron создаст её рядом с файлом в .videron-sync. После этого передайте всю папку на второй компьютер.")))
                .when(store.encrypted(),|d|d.child(sub(p).child(crate::tr("История будет зашифрована. Сохранённые ключи привязаны к прежней копии. При следующем открытии потребуется пароль."))))
                .when_some(watch.error,|d,e|d.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(e))))
                .child(row().justify_end().child(primary("sync-start",Command::SyncCheck,p,cx).child(crate::tr("Включить сверку"))));
        }
        if let Some(c) = &watch.conflict {
            return comparison::panel(
                c,
                &watch.comparison_scroll,
                watch.busy,
                self.library.server.transfer.link.is_some(),
                p,
                cx,
            );
        } else {
            body=body.child(row().when(watch.busy, |r|r.child(crate::activity::inline("folder-sync-progress",p)))
                .child(heading().child(crate::tr(watch.label()))))
                .child(sub(p).child(crate::tr(if watch.waiting.is_some(){"Открытая заметка изменилась. Можно обновить её сейчас или выйти из заметки, чтобы применить изменения позже."}else{"Videron автоматически сверяет изменения, пока пространство открыто. На втором компьютере откройте эту же папку."})))
                .when(self.library.server.transfer.link.is_none(),|d|d.child(sub(p).child(crate::tr("Облачный диск должен передавать Videron.space и скрытую папку .videron-sync целиком. Статус показывает только локальную сверку."))))
                .when_some(watch.error,|d,e|d.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(e))))
                .child(row().justify_end().child(primary("sync-now",Command::SyncCheck,p,cx).child(crate::tr(if watch.busy{"Сверяю…"}else if watch.waiting.is_some(){"Обновить заметку"}else{"Сверить сейчас"}))));
        }
        body
    }
}
