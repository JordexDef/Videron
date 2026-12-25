# Videron для компьютера · Предварительная версия на Rust

[Скачать для Windows x64](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.1/Videron-0.1.0-preview.1-windows-amd64.zip) · [Описание выпуска и контрольная сумма](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.1) · [English](README.md)

Videron — записная книжка с картой. Раскладывайте заметки по папкам, связывайте идеи и приближайте карту, чтобы читать записи прямо на ней. В заметки можно добавлять текст с форматированием, рисунки, таблицы с формулами и списки задач.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/map-dark.png">
  <img src="docs/media/map-light.png" alt="Пример пространства Videron со связанными заметками на карте" width="100%">
</picture>

[Тёмная тема](docs/media/map-dark.png) · [Светлая тема](docs/media/map-light.png)

## Как начать

1. Скачайте ZIP для Windows x64 и распакуйте архив целиком.
2. Запустите `Videron-Map.exe`. Оставьте рядом с ним `WebView2Loader.dll` для HTML-расширений.
3. Нажмите **Ctrl+N**, чтобы создать заметку, **Ctrl+K** для поиска или **F1** для справки по клавишам.

В этой ветке находится нативный клиент на Rust и GPUI. Сначала попробуйте его на копии пространства. [Стабильный клиент на Go и сервер Videron Sync](https://github.com/JordexDef/Videron/tree/main) остаются в ветке `main`.

## Документация

- [Руководство](docs/guide.ru.md) описывает редакторы, поиск, шифрование, синхронизацию и восстановление данных.
- [Навигатор по коду](docs/desktop-code.ru.md) поможет найти реализацию функций и тесты.
- Для [Windows ARM64](docs/windows-arm64.md) и [Linux](docs/linux-arm64.md) есть отдельные инструкции по сборке.

## Сборка для Windows x64

Вам понадобятся PowerShell, Rust GNU (`x86_64-pc-windows-gnu`), MinGW-w64 (GCC, G++ и windres), CMake, Ninja и Go 1.26.11 или новее с cgo для адаптера синхронизации.

```powershell
git clone --branch rust --single-branch https://github.com/JordexDef/Videron.git Videron-Rust
cd Videron-Rust
./tools/build-local.ps1 -Package
```

Скрипт запускает тесты, проверяет открытие окна и создаёт архив `output/windows-amd64/Videron-Map.zip`. Запустить основные тесты без интерфейса можно командой `cargo test --locked --no-default-features`.
