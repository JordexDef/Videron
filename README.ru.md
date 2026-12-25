<h1 align="center">
  <img src="docs/media/videron.svg" alt="Videron" width="100%">
</h1>

<p align="center"><strong>Rust · 0.1.0 Preview 1</strong><br>Нативный клиент для работы с картой заметок на Rust и GPUI.</p>

<p align="center">
  <a href="https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.1/Videron-0.1.0-preview.1-windows-amd64.zip"><img src="docs/media/windows.svg" height="48" alt="Скачать для Windows x64 · ZIP"></a>
</p>

<p align="center">
  <a href="https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.1">Выпуск</a> ·
  <a href="docs/guide.ru.md">Справка</a> ·
  <a href="https://github.com/JordexDef/Videron/blob/main/README.ru.md">Стабильная</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <a href="docs/media/route.png"><img src="docs/media/route.png" width="49%" alt="Маршрут по карте и карточка чтения"></a>
  <a href="docs/media/canvas.png"><img src="docs/media/canvas.png" width="49%" alt="Заметка-холст с фигурами и таблицей"></a>
  <br><sub>Слева — маршрут по заметкам в светлой теме. Справа — рисунок и таблица на тёмном холсте.</sub>
</p>

Связывайте заметки тегами, открывайте папки как отдельные карты и приближайте их для чтения. Храните текст, рисунки и формулы вместе и ищите записи без подключения к сети.

## Как начать

**Предварительная сборка.** Попробуйте её на копии пространства. [Стабильное приложение и сервер Videron Sync](https://github.com/JordexDef/Videron/blob/main/README.ru.md) остаются в ветке `main`.

1. Скачайте ZIP для Windows x64 и распакуйте архив целиком.
2. Запустите `Videron-Map.exe`. Оставьте рядом с ним `WebView2Loader.dll` для HTML-расширений.
3. Нажмите **Ctrl+N**, чтобы создать заметку, **Ctrl+K** для поиска или **F1** для справки по клавишам.

<a href="https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.1">Описание выпуска и контрольная сумма SHA-256</a>

<details>
<summary><strong>Карта в обеих темах</strong></summary>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/map-dark.png">
  <img src="docs/media/map-light.png" alt="Пример пространства Videron со связанными заметками на карте" width="100%">
</picture>

[Тёмная тема](docs/media/map-dark.png) · [Светлая тема](docs/media/map-light.png)

</details>

## Документация

- [Руководство](docs/guide.ru.md) описывает редакторы, поиск, шифрование, синхронизацию и восстановление данных.
- [Навигатор по коду](docs/desktop-code.ru.md) поможет найти реализацию функций и тесты.
- Для [Windows ARM64](docs/windows-arm64.md) и [Linux](docs/linux-arm64.md) есть отдельные инструкции по сборке.

## Сборка для Windows x64

<details>
<summary><strong>Зависимости, сборка и проверка</strong></summary>

Вам понадобятся PowerShell, Rust GNU (`x86_64-pc-windows-gnu`), MinGW-w64 (GCC, G++ и windres), CMake, Ninja и Go 1.26.11 или новее с cgo для адаптера синхронизации.

```powershell
git clone --branch rust --single-branch https://github.com/JordexDef/Videron.git Videron-Rust
cd Videron-Rust
./tools/build-local.ps1 -Package
```

Скрипт запускает тесты, проверяет открытие окна и создаёт архив `output/windows-amd64/Videron-Map.zip`. Запустить основные тесты без интерфейса можно командой `cargo test --locked --no-default-features`.

</details>

---

<p align="center">
  <a href="docs/guide.ru.md">Справка</a> ·
  <a href="https://github.com/JordexDef/Videron/tree/main">Основная ветка</a> ·
  <a href="https://github.com/JordexDef/Videron/issues">Сообщить об ошибке</a> ·
  <a href="README.md">English</a>
</p>
