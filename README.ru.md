<h1 align="center">
  <img src="docs/media/videron.svg" alt="Videron" width="100%">
</h1>

<p align="center"><strong>Rust · 0.1.0 Preview 4</strong><br>Нативный клиент для работы с картой заметок на Rust и GPUI.</p>

<p align="center">
  <a href="#скачать">Скачать</a> ·
  <a href="docs/guide.ru.md">Справка</a> ·
  <a href="https://github.com/JordexDef/Videron/releases/latest">Стабильные сборки</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <a href="docs/media/map-demo.gif">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/map-demo.png">
      <img src="docs/media/map-demo.gif" alt="Приближение карты, перенос заметки, открытие двойным щелчком и отметка задачи" width="100%">
    </picture>
  </a>
  <br><sub>Двигайте карту двумя пальцами. Меняйте масштаб щипком или колёсиком мыши. Перетащите заметку и откройте её двойным щелчком. &nbsp;·&nbsp; <a href="docs/media/map-demo.gif">Открыть GIF</a></sub>
</p>

Связывайте заметки тегами, открывайте папки как отдельные карты и приближайте их для чтения. Храните текст, рисунки и формулы вместе и ищите записи без подключения к сети.

## Скачать

Выберите **приложение** для своего компьютера. Сервер нужен только тем, кто сам размещает службу синхронизации.

| Система | Приложение | Сервер Videron Sync |
|:--|:--|:--|
| macOS | [Apple silicon ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-macOS-arm64.zip) · [Intel ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-macOS-x86_64.zip) | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-macOS-universal.tar.gz) |
| Windows · x64 | [**Установщик**](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-Setup-amd64.exe) · [ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-windows-amd64.zip) | [EXE](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-windows-amd64.exe) |
| Windows · ARM64 | [**Установщик**](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-Setup-arm64.exe) · [ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-windows-arm64.zip) | [EXE](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-windows-arm64.exe) |
| Linux · x64 | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-linux-amd64.tar.gz) | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-linux-amd64.tar.gz) |
| Linux · ARM64 | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-linux-arm64.tar.gz) | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-linux-arm64.tar.gz) |

[Приложение · Preview 4](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.4) · [SHA-256](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/SHA256SUMS.txt) · [Установка и обновления Windows](docs/windows-updates.ru.md)

[Videron Sync · Preview 2](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.2) · [SHA-256](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/SHA256SUMS.txt) · [Стабильная версия](https://github.com/JordexDef/Videron/releases/latest)

**Попробуйте на копии пространства.** Перед синхронизацией остановите сервер, сохраните полную копию его данных и локальных пространств, обновите все клиенты и прочитайте [порядок обновления](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.2). При синхронизации история может автоматически сократиться до 64 версий. Старые серверы не читают упакованные проекты.

- **macOS** — выберите ZIP для своего процессора, распакуйте архив и перенесите `Videron.app` в «Программы». У сборки локальная подпись без нотариального заверения Apple. macOS может заблокировать первый запуск. Если вы подписывали приложение собственным сертификатом, перед заменой [проверьте совместимость подписей](docs/macos-preflight.ru.md#подпись-обновлений).
- **Windows** — запустите установщик один раз. В **Настройки → Общие** можно проверить подписанные обновления или отключить автопроверку. Для переносимого профиля распакуйте ZIP и перед запуском создайте пустой `videron-portable.txt` рядом с `Videron-Map.exe`. Windows может предупредить о неизвестном издателе. На ARM64 нет диктовки, запуск на самом устройстве ещё не проверяли.
- **Linux** — распакуйте архив и запустите `./Videron-Map` из этой папки. Оставьте каталог `videron-voice` рядом с приложением.

<details>
<summary><strong>Маршруты и холст</strong></summary>

<p align="center">
  <a href="docs/media/route.png"><img src="docs/media/route.png" width="49%" alt="Маршрут по карте и карточка чтения"></a>
  <a href="docs/media/canvas.png"><img src="docs/media/canvas.png" width="49%" alt="Заметка-холст с фигурами и таблицей"></a>
  <br><sub>Слева — маршрут по заметкам в светлой теме. Справа — рисунок и таблица на тёмном холсте.</sub>
</p>

</details>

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
- Для [Windows ARM64](docs/windows-arm64.md), [Linux](docs/linux-arm64.md) и [macOS](docs/macos-preflight.ru.md) есть отдельные инструкции по сборке.

## Сборки из исходников

Разработка клиента на Rust идёт в `main`. После изменений кода [GitHub Actions](https://github.com/JordexDef/Videron/actions?query=branch%3Amain) запускает тесты и собирает архивы для Windows x64, Linux x64 и macOS. Войдите в GitHub, откройте успешный запуск и скачайте архив с контрольной суммой из **Artifacts**. Это тестовые сборки.

[Сборки Windows и Linux для ARM64](https://github.com/JordexDef/Videron/actions/workflows/arm64.yml) запускаются вручную в GitHub Actions.

**[Сборки для Mac](https://github.com/JordexDef/Videron/actions/workflows/macos.yml?query=branch%3Amain)** · Выберите `arm64` для Apple Silicon или `x86_64` для Intel. Внутри скачанного архива лежит `Videron.zip` с приложением. У тестовых сборок локальная подпись без Developer ID и нотариализации.

Для дополнительных проверок совместимости клонируйте ветку `go` в папку `Videron` рядом с `Videron-Rust`. Для обычной сборки клиента достаточно этого репозитория.

## Сборка для Windows x64

<details>
<summary><strong>Зависимости, сборка и проверка</strong></summary>

Вам понадобятся PowerShell, Rust GNU (`x86_64-pc-windows-gnu`), MinGW-w64 (GCC, G++ и windres), CMake, Ninja и Go 1.26.11 или новее с cgo для адаптера синхронизации.

```powershell
git clone --branch main --single-branch https://github.com/JordexDef/Videron.git Videron-Rust
cd Videron-Rust
./tools/build-local.ps1 -Package
```

Скрипт запускает тесты, проверяет открытие окна и создаёт архив `output/windows-amd64/Videron-Map.zip`. Запустить основные тесты без интерфейса можно командой `cargo test --locked --no-default-features`. Для сборки установщика затем выполните `./tools/windows-delivery.ps1 -Arch amd64 -TestInstall`. Подробнее в [инструкции для Windows](docs/windows-updates.ru.md).

</details>

---

<p align="center">
  <a href="docs/guide.ru.md">Справка</a> ·
  <a href="https://github.com/JordexDef/Videron/tree/go">Клиент и сервер на Go</a> ·
  <a href="https://github.com/JordexDef/Videron/issues">Сообщить об ошибке</a> ·
  <a href="README.md">English</a>
</p>
