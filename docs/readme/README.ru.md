<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Массовое удаление программ Windows, очистка остатков и поддержание чистоты на ПК.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Быстрая нативная версия Bulk Crap Uninstaller, написанная на Rust, для Windows 10 и 11 (x64 &amp; Arm64).</p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/github/v/release/5wi5wi/RBU-Rust-Bulk-Uninstaller?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Latest%20Release" alt="Latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases"><img src="https://img.shields.io/github/downloads/5wi5wi/RBU-Rust-Bulk-Uninstaller/total?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Downloads" alt="Total downloads"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/5wi5wi/RBU-Rust-Bulk-Uninstaller/ci.yml?branch=main&amp;style=for-the-badge&amp;logo=githubactions&amp;logoColor=white&amp;label=CI" alt="CI build status"></a>
    <a href="#installation"><img src="https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20ARM64-0078D4?style=for-the-badge&amp;logo=windows11&amp;logoColor=white" alt="Platform: Windows x64 and ARM64"></a>
    <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-3da639?style=for-the-badge&amp;logo=opensourceinitiative&amp;logoColor=white" alt="License: MIT or Apache-2.0"></a>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Built_with-Rust-000000?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Built with Rust"></a>
    <a href="https://rustyard.store/apps/rbu/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" height="28"></a>
  </p>
  <p>
    <a href="../../README.md">English</a> ·
    <a href="README.uk.md">Українська</a> ·
    <a href="README.zh-CN.md">简体中文</a> ·
    <a href="README.tr.md">Türkçe</a> ·
    <a href="README.hi.md">हिन्दी</a> ·
    <a href="README.es.md">Español</a> ·
    <a href="README.ar.md">العربية</a> ·
    <a href="README.fr.md">Français</a> ·
    <a href="README.pt.md">Português</a> ·
    <a href="README.id.md">Bahasa Indonesia</a> ·
    <strong>Русский</strong>
  </p>
  <!-- Pending listings: uncomment each line once the package is live.
    <img src="https://img.shields.io/badge/Scoop-RBU-2f81f7?style=for-the-badge" alt="Scoop">
    <img src="https://img.shields.io/badge/WinGet-RBU-0078D4?style=for-the-badge" alt="WinGet">
  -->
</div>

---

RBU — независимое переписывание [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller) на Rust, выполненное с нуля. Поставляется в виде самодостаточных нативных исполняемых файлов (без среды выполнения .NET, без WebView2, без фоновой службы и без телеметрии) с настольным приложением `egui` в стиле Fluent и сценарным CLI на общем движке.

> [!NOTE]
> RBU вдохновлён BCU, но не связан с Klocman или проектом BCU и не одобрен ими.

## Скриншоты

| Тёмная | Светлая |
| --- | --- |
| ![Тёмная тема RBU](../../assets/screenshot-dark.png) | ![Светлая тема RBU](../../assets/screenshot-light.png) |

<details>
<summary>Другие экраны (Диспетчер автозагрузки, Остатки, Параметры)</summary>

| Диспетчер автозагрузки | Мастер: Остатки | Параметры |
| --- | --- | --- |
| ![Диспетчер автозагрузки](../../assets/screenshot-startup-dark.png) | ![Мастер: Остатки](../../assets/screenshot-leftovers-dark.png) | ![Параметры](../../assets/screenshot-settings-dark.png) |

</details>

### Сравнение RBU и BCU

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Основные возможности

- **Интерфейс на 11 языках:** мгновенное переключение без дополнительных зависимостей для English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia и Русский, с резервными шрифтами для различных письменностей и поддержкой письма справа налево (RTL) для арабского.
- **Параллельное обнаружение из 14 источников:** Реестр (HKLM/HKCU 32- и 64-бит), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, осиротевшие приложения и пользовательские портативные папки — плюс компоненты Windows и обновления, включаемые по желанию.
- **Современный интерфейс Fluent:** четырёхзонная компоновка, Диспетчер автозагрузки, сгруппированная виртуализированная таблица, древовидная карта занимаемого места на диске, выдвижная панель Инспектора, ранжированный поиск и темы Тёмная/Светлая/Система без мерцания.
- **Умное массовое и принудительное удаление:** порядок с приоритетом интерактивного режима, опциональный параллельный запуск не-MSI деинсталляторов, проверки завершения с учётом Chromium, хуки до и после удаления, **Повторить** / **Завершить зависшие** и **Принудительное удаление** для сломанных деинсталляторов.
- **Безопасная очистка остатков и карантина:** очистка файлов и реестра с оценкой уверенности и защитными проверками, карантин с проверкой SHA-256, переход на Корзину как запасной вариант и аутентифицированные резервные копии `.reg`.
- **Быстрый разбор и мощные инструменты:** проверки подписей, кэш использования диска, выбор при перекрёстном поиске, теги, сопоставление по **Целевому окну**, пресеты `.rbul`/`.bcul`, контекстное меню проводника, история удаления и проверенные обновления.

## Безопасность прежде всего

Перед тем как делиться конфиденциальными сведениями, прочитайте [рекомендации по конфиденциальному сообщению о проблемах](../../SECURITY.md). Для обычных исправлений см. [руководство участника](../../CONTRIBUTING.md).

- **Запускается без повышения прав** — так задумано: права администратора нужны только при удалении приложений для всех пользователей, ключей HKLM или создании точек восстановления. Опция **Параметры → Общие → Всегда запускать от имени администратора** запрашивает UAC при открытии GUI; при отмене работа продолжается без повышенных прав.
- **Карантин:** Восстанавливайте с той же учётной записью и тем же уровнем повышения прав. Обычные сеансы используют `%LOCALAPPDATA%\rbu\quarantine` для данных пользователя. Сеансы с повышенными правами используют `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. Старые пользовательские пакеты нельзя восстановить с повышенными правами. Очистка между томами требует подтверждённого переноса в Корзину. Машинные данные восстановления в `%ProgramData%\RBU-Recovery-v1\<SID>` не удаляются командами `/PURGEDATA` и `rbu self-clean --all`; удаляйте выбранный машинный пакет явно командой `rbu quarantine purge BATCH_ID --machine --yes` в сеансе с повышенными правами.
- **Резервные копии реестра:** Восстанавливайте HKCU без повышения прав. Для HKLM просмотрите пакет с правами администратора и подтвердите командой `rbu quarantine restore BATCH_ID --machine --yes`. Восстановление сохраняет представление реестра и пропускает идентичные значения. При конфликтующих значениях затронутый файл откатывается.
- **Жёсткие защитные барьеры:** запретный список системных путей, защита общих остатков, проверки на общие имена и строгие блокировки Принудительного удаления для защищённых, системных, Store/AppX, игровых лаунчеров, MSI и системно-корневых записей.
- **Безопасность памяти:** `rbu-core`, `rbu-cli` и `rbu-gui` обеспечивают `#![forbid(unsafe_code)]`; весь FFI Win32/WinRT изолирован в `rbu-win32`.

<a id="installation"></a>

## Установка

Загрузите последнюю версию с [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| Платформа | Установщик | Портативный ZIP |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Установщик:** поддерживает установку для одного пользователя (без прав администратора) или для всех пользователей, дополнительные ярлыки и добавление `rbu` в `PATH`.
- **Портативная версия:** распакуйте и запустите `rbu-gui.exe` или `rbu.exe`.
- **Обновления:** при автоматической установке проверяется SHA-256 и предпринимается попытка проверки аттестации сборки GitHub для конкретного рабочего процесса и тега выпуска с помощью GitHub CLI в стандартном каталоге Program Files. Без `RBU_REQUIRE_ATTESTATION=1` отсутствующий или неаутентифицированный CLI пропускает аттестацию с предупреждением. Неудачная проверка аттестации или отсутствующий либо неаутентифицированный CLI при `RBU_REQUIRE_ATTESTATION=1` приводит к отказу от обновления.

> [!WARNING]
> Подпись Authenticode необязательна. Windows SmartScreen может предупреждать о неподписанных сборках. Контрольная сумма позволяет обнаружить изменения файлов. Убедитесь в происхождении с помощью аттестации ниже.

<details>
<summary>Контрольный список сопровождающего для выпуска и подписи</summary>

**Сопровождающим.** Дождитесь, пока CI основной ветки, включая тесты выпуска, успешно пройдёт на точном коммите-кандидате, прежде чем создавать тег новой версии. Защитите теги выпусков от изменения и удаления с помощью правил репозитория. Если выпуск не удался, при изменении его коммита нужен новый тег. Для подписи выпусков настройте `RBU_SIGNING_PFX` (PFX в base64) и `RBU_SIGNING_PASSWORD` как секреты Actions. Установите переменную репозитория `RBU_REQUIRE_SIGNATURE=true`, чтобы блокировать неподписанные выпуски. Подпись выполняется только для тегов. Издатель повторно проверяет тег и сравнивает дайджест каждого чернового файла перед публикацией.

</details>

### Проверка происхождения выпуска

Сравните SHA-256 загруженного файла с записью для точно такого же имени файла в `SHA256SUMS.txt`. Совпадение подтверждает целостность локальной копии. Чтобы проверить происхождение сборки, сверьте аттестацию с ожидаемым репозиторием, рабочим процессом и тегом версии. Подставьте версию и имя загруженного файла.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

Если проверка не прошла, остановитесь до установки. Автоматическое обновление принимает только канал выпусков этого проекта. Проверки Authenticode для установленных деинсталляторов не связаны с происхождением выпуска.

### Удаление и очистка

- **Установка Inno Setup:** удалите RBU через Параметры Windows или запустите деинсталлятор с `/VERYSILENT /PURGEDATA` для тихого удаления, которое также удаляет сохранённые параметры, историю удаления, журналы, файлы в карантине и резервные копии `.reg`. Это относится только к профилю текущего пользователя; машинные данные восстановления в `%ProgramData%\RBU-Recovery-v1` не удаляются — удаляйте выбранные пакеты командой `rbu quarantine purge BATCH_ID --machine --yes` из сеанса с повышенными правами.
- Если зарегистрирована другая установка RBU или ей принадлежит команда проводника либо маркер PATH, при очистке общие пользовательские данные сохраняются. Только средство обновления освобождает заброшенные сеансы обновления.
- **Портативная версия / Scoop:** `rbu self-clean --dry-run` показывает предстоящие удаления. Запустите `rbu self-clean --cache-only --yes`, чтобы очистить кэши времени выполнения RBU (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) и файлы атомарной записи `.tmp` (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`), или `rbu self-clean --all --yes`, чтобы также удалить все сохранённые пользовательские данные RBU. `rbu self-clean --all` удаляет только данные RBU текущего пользователя; машинные пакеты восстановления в `%ProgramData%\RBU-Recovery-v1` не удаляются — удаляйте выбранные пакеты явно командой `rbu quarantine purge BATCH_ID --machine --yes` в сеансе с повышенными правами.

## Быстрый старт

### GUI

Запустите `rbu-gui.exe`. Используйте боковую панель для поиска, фильтрации, группировки приложений и назначения тегов, выбирайте всё, что хотите удалить, по результатам разных поисков и нажмите **Удалить** (или **Удалить тихо** / **Принудительное удаление**).

Откройте файл, папку или ярлык напрямую с помощью `rbu-gui.exe --target-path <path>` или перетащите их на `rbu-gui.exe`. Включите пользовательское меню проводника **Удалить с помощью RBU в проводнике** в разделе **Параметры → Интеграция с проводником**.

| Сочетание клавиш | Действие |
| --- | --- |
| `Ctrl+F` | Перевести фокус в поиск |
| `F5` | Повторное сканирование приложений |
| `Ctrl+A` | Выбрать все видимые приложения |
| `Up` / `Down` / `Space` | Навигация по строкам / переключение флажка (или захват активного **Целевого окна**) |
| `Delete` | Открыть мастер удаления для выбранных элементов |
| `Esc` | Отмена **Целевого окна** или закрытие активного модального окна |

### CLI

Простые списки `.bcul` содержат не более 4 096 записей. Слишком большие импорты отклоняются целиком. При неоднозначном имени укажите точный идентификатор установленного приложения. GUI исключает защищённые приложения из выбора пресетов.

Запустите `rbu --help` или `rbu <command> --help`, чтобы увидеть все параметры.

```powershell
# List and filter installed apps
rbu list --source winget --filter git

# Filter by drive; optionally include lazy-loaded Windows components and updates
rbu list --drive D:\ --json
rbu list --include-features --include-updates

# Preview an uninstall without making changes
rbu uninstall "winget:Git.Git" --dry-run

# Quiet uninstall with restore point and leftover cleanup
rbu uninstall "winget:Git.Git" --yes --quiet --restore-point --remove-junk good
# Review the dry run before including settings and personal files.
rbu uninstall "winget:Git.Git" --dry-run --remove-junk good --include-app-data

# Register locked leftovers for deletion at next reboot (elevated, requires --remove-junk)
rbu uninstall "winget:Git.Git" --yes --quiet --remove-junk good --delete-on-reboot

# Run a reusable .rbul preset (preview first)
rbu uninstall --preset .\cleanup.rbul --dry-run --json

# Import a read-only .bcul list; --dry-run shows detected Installer Quirks
rbu uninstall --preset .\other-pc.bcul --dry-run

# Maintenance utilities
rbu scan-junk "winget:Git.Git"
rbu dead-registry --dry-run
rbu program-files --remove --dry-run
rbu startup list
rbu quarantine list
rbu quarantine restore <BATCH_ID> --dry-run
rbu quarantine purge <BATCH_ID> --machine --dry-run
rbu self-clean --dry-run
rbu export apps.json
rbu restore-point create --description "before cleanup"
rbu update --check
```

Для портативных обновлений JSON сообщает `handed_off: true`, когда запускается вспомогательный компонент. CLI оставляет `applied` равным false, пока установку нельзя подтвердить. При последующем вызове `rbu update --check --json` поле `last_portable_result` показывает последний записанный результат для этой установки, если он доступен.

**Коды выхода:** `0` — успех · `1` — ошибка/прерывание · `2` — ошибка использования · `3` — частичный успех · `4` — требуется перезагрузка.

<details>
<summary>Технический контракт CLI (проверка подписей, команды Windows, миграция скриптов)</summary>

**Проверка подписей.** Фоновые проверки в GUI и `--verify-signatures` используют офлайн-проверку Authenticode, включая каталоги Windows. Статус JSON `valid` не включает проверку отзыва; устаревшее значение `valid_offline` читается как `valid`. Добавьте `--verify-revocation`, чтобы запросить проверку отзыва цепочки Windows, которая может обращаться к центрам сертификации. Успешные проверки сообщают `valid_with_revocation`. `unsigned` означает, что подпись не найдена, а `unchecked` — что вердикт не получен. Повторите сканирование, если проверяемый исполняемый файл изменился до запуска.

**Команды Windows.** RBU запускает нативные EXE-деинсталляторы. Имена без пути разрешаются только в EXE из System32 или PATH. WinGet и Chocolatey требуют собственные исполняемые файлы. Установки Scoop, имеющие только CMD- или PowerShell-шим, пропускаются. Файлы BAT, CMD, PS1 и MSI нельзя запускать напрямую. Удаление MSI выполняется через msiexec.exe. Для доверенного пользовательского хука явно укажите EXE интерпретатора и просмотрите команду перед подтверждением в мастере.

**Миграция скриптов.** Выполните пробный запуск с `--dry-run`, затем замените его на `--yes`, чтобы авторизовать `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge` или `self-clean`. Для восстановления HKLM с повышенными правами используйте `rbu quarantine restore BATCH_ID --machine --yes`. Без подтверждения команда завершается с кодом 2 без запроса. Используйте один и тот же режим в обоих запусках. CLI по умолчанию использует `--quiet` и пропускает приложения без тихой команды. Используйте `--interactive`, чтобы запустить обычный деинсталлятор поставщика. Конвейеры и `--json` влияют только на вывод. Пропуски возвращают код 3 даже при предварительном просмотре. Просмотрите `plan` и отчёт об очистке перед запуском. Компонентам Windows требуется повышение прав, а удалению при перезагрузке также нужны права администратора. Требования конкретных поставщиков и активные блокировки могут изменить результат.

</details>

<details>
<summary>Просмотр остатков и восстановление резервных копий автозагрузки</summary>

Используйте поиск остатков, чтобы искать по имени приложения после его удаления.
Снимите флажок, чтобы сохранить конкретный файл. RBU пропускает папки, которые не может
полностью перечислить. Используйте **Открыть папку**, чтобы просмотреть их в проводнике. В командной строке
`--remove-junk` сохраняет данные приложения, если не добавить `--include-app-data`.
Порог уверенности и проверки общих путей по-прежнему действуют.

Остатки личных документов и файлов сохранений помечаются для проверки, по умолчанию не выбираются и пропускаются, если их не выбрать явно. В таблице `scan-junk` CLI они отмечаются в столбце `REVIEW`, а причина объясняется в столбце `REASON`.

Перед удалением записи автозагрузки RBU сохраняет копию в пакете карантина
в `%LOCALAPPDATA%\rbu\quarantine` (или `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
для общих машинных записей в сеансе с повышенными правами). Удаление
прекращается, если сохранение не удалось. Храните эти пакеты конфиденциально:
они могут содержать аргументы командной строки и определения задач.

- Восстановите резервную копию автозагрузки из **Истории** в GUI или через CLI:
  найдите идентификатор пакета командой `rbu quarantine list` и выполните
  `rbu quarantine restore <BATCH_ID> --yes` (предварительный просмотр — с `--dry-run`).
- Для машинных записей, сохранённых с правами администратора, выполните
  `rbu quarantine restore <BATCH_ID> --machine --yes` от имени администратора
  (предварительный просмотр — с `--dry-run`).
- Восстановление возвращает значения Run/RunOnce в исходное представление реестра,
  запланированные задачи и файлы/ярлыки папки автозагрузки без перезаписи
  существующих записей.

</details>

## Сборка из исходного кода

Требуются Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK и PowerShell. При сборке установщика загружается портативная копия Inno Setup 6.7.1, а перед распаковкой проверяется закреплённая контрольная сумма SHA-256.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Используйте одну и ту же цель для компиляции и упаковки. Для ARM64 замените `x86_64` на `aarch64` как в целевом триплете, так и в исходном каталоге. Чтобы собрать пакеты выпуска в `dist\`:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>Измерения кадров</summary>

Запустите два теста на 5 000 записей независимо друг от друга в тестовом профиле Windows. Каждый измеряет медиану 12 кадров egui в headless-режиме после прогрева. Пиковый рабочий набор каждого тестового исполняемого файла измеряйте отдельно. Результаты включают подготовку компоновки и фигур, но не учитывают отрисовку GPU.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

Журнал в реальном времени отображает последние 1 024 сообщения. Копирование журнала экспортирует весь сеанс.

</details>

---

<a id="license"></a>

## Лицензия

Двойное лицензирование на ваш выбор: [MIT](../../LICENSE-MIT) или [Apache-2.0](../../LICENSE-APACHE).
