<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Масове видалення програм Windows, очищення залишків і підтримання чистоти на ПК.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Швидке нативне переписування Bulk Crap Uninstaller мовою Rust для Windows 10 і 11 (x64 &amp; Arm64).</p>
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
    <strong>Українська</strong> ·
    <a href="README.zh-CN.md">简体中文</a> ·
    <a href="README.tr.md">Türkçe</a> ·
    <a href="README.hi.md">हिन्दी</a> ·
    <a href="README.es.md">Español</a> ·
    <a href="README.ar.md">العربية</a> ·
    <a href="README.fr.md">Français</a> ·
    <a href="README.pt.md">Português</a> ·
    <a href="README.id.md">Bahasa Indonesia</a> ·
    <a href="README.ru.md">Русский</a>
  </p>
  <!-- Pending listings: uncomment each line once the package is live.
    <img src="https://img.shields.io/badge/Scoop-RBU-2f81f7?style=for-the-badge" alt="Scoop">
    <img src="https://img.shields.io/badge/WinGet-RBU-0078D4?style=for-the-badge" alt="WinGet">
  -->
</div>

---

RBU — незалежне чисте переписування [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller) мовою Rust. Він постачається як самодостатні нативні двійкові файли (без середовища виконання .NET, без WebView2, без фонової служби, без телеметрії) з настільним застосунком `egui` у стилі Fluent і сценарним CLI, які спільно використовують один рушій.

> [!NOTE]
> RBU натхненний BCU, але не пов'язаний із Klocman чи проєктом BCU і не схвалений ними.

## Знімки екрана

| Темна | Світла |
| --- | --- |
| ![Темна тема RBU](../../assets/screenshot-dark.png) | ![Світла тема RBU](../../assets/screenshot-light.png) |

<details>
<summary>Більше екранів (Менеджер автозапуску, Залишки, Налаштування)</summary>

| Менеджер автозапуску | Залишки майстра | Налаштування |
| --- | --- | --- |
| ![Менеджер автозапуску](../../assets/screenshot-startup-dark.png) | ![Залишки майстра](../../assets/screenshot-leftovers-dark.png) | ![Налаштування](../../assets/screenshot-settings-dark.png) |

</details>

### Порівняння RBU і BCU

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Основні можливості

- **11 мов інтерфейсу:** миттєве перемикання без залежностей для English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia і Русский, із запасними шрифтами для різних систем письма та підтримкою RTL в арабській.
- **Паралельне виявлення з 14 джерел:** реєстр (HKLM/HKCU 32- і 64-біт), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, осиротілі програми та власні портативні папки — а також додаткові компоненти й оновлення Windows на вибір.
- **Сучасний інтерфейс Fluent:** чотиризонна розкладка, Менеджер автозапуску, згрупована віртуалізована таблиця, деревна карта займаного місця на диску, висувний Інспектор, ранжований пошук і теми Темна/Світла/Система без блимання.
- **Розумне масове та примусове видалення:** спершу інтерактивний порядок, паралельні запуски для не-MSI на вибір, перевірки виходу з урахуванням Chromium, хуки до та після, **Повторити** / **Завершити завислий** і **Примусове видалення** для зламаних засобів видалення.
- **Безпечне очищення залишків і карантину:** очищення файлів і реєстру з оцінкою достовірності та обмеженнями перевірки, карантин із перевіркою SHA-256, резервний варіант через Кошик і автентифіковані резервні копії `.reg`.
- **Швидкий тріаж і потужні інструменти:** перевірки підписів, кеш використання диска, вибір, збережений між пошуками, теги, зіставлення з **Вікном призначення**, пресети `.rbul`/`.bcul`, контекстне меню Провідника, історія та перевірені оновлення.

## Безпека передусім

Перед тим як ділитися конфіденційними даними, прочитайте [вказівки щодо приватного звітування](../../SECURITY.md). Для звичайних виправлень див. [посібник із внеску](../../CONTRIBUTING.md).

- **Запускається без підвищення прав** за задумом — підвищуйте права лише для видалення програм для всіх користувачів, ключів HKLM або створення точок відновлення. Необов'язковий параметр **Налаштування → Загальні → Завжди запускати від імені адміністратора** запитує UAC під час відкриття GUI; після скасування робота триває без підвищення прав.
- **Карантин:** Відновлюйте з тим самим обліковим записом і тим самим рівнем підвищення прав. Звичайні сеанси використовують `%LOCALAPPDATA%\rbu\quarantine` для даних користувача. Сеанси з підвищеними правами використовують `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. Старі користувацькі пакети не можна відновити з підвищеними правами. Очищення між томами потребує підтвердженого перенесення до Кошика. Машинні дані відновлення в `%ProgramData%\RBU-Recovery-v1\<SID>` не видаляються командами `/PURGEDATA` та `rbu self-clean --all`; видаляйте вибраний машинний пакет явно командою `rbu quarantine purge BATCH_ID --machine --yes` у сеансі з підвищеними правами.
- **Резервні копії реєстру:** Відновлюйте HKCU без підвищення прав. Для HKLM перегляньте пакет як адміністратор і підтвердьте командою `rbu quarantine restore BATCH_ID --machine --yes`. Відновлення зберігає подання реєстру та пропускає однакові значення. У разі конфліктних значень уражений файл відкочується.
- **Жорсткі обмеження:** чорний список системних шляхів, захист спільних залишків, перевірки загальних назв і суворі блокування **Примусового видалення** для елементів **Захищено**, системних елементів, Store/AppX, ігрових лаунчерів, MSI та елементів кореня системи.
- **Безпека пам'яті:** `rbu-core`, `rbu-cli` і `rbu-gui` забезпечують `#![forbid(unsafe_code)]`; усі FFI Win32/WinRT ізольовані в `rbu-win32`.

<a id="installation"></a>

## Встановлення

Завантажте останній випуск з [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| Платформа | Інсталятор | Портативний ZIP |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Інсталятор:** підтримує встановлення для окремого користувача (без прав адміністратора) або для всіх користувачів, необов'язкові ярлики та додавання `rbu` до `PATH`.
- **Портативна версія:** розпакуйте та запустіть `rbu-gui.exe` або `rbu.exe`.
- **Оновлення:** автоматичне встановлення перевіряє SHA-256 і намагається підтвердити атестацію збірки GitHub для точного робочого процесу випуску й тегу за допомогою GitHub CLI у стандартній папці Program Files. Без `RBU_REQUIRE_ATTESTATION=1` відсутній або неавтентифікований CLI пропускає атестацію з попередженням. Невдала перевірка атестації, а також відсутній або неавтентифікований CLI за `RBU_REQUIRE_ATTESTATION=1` спричиняють відмову від оновлення.

> [!WARNING]
> Підпис Authenticode необов'язковий. Windows SmartScreen може попереджати про непідписані збірки. Контрольна сума дає змогу виявити зміни файлів. Перевірте походження за допомогою атестації нижче.

<details>
<summary>Контрольний список супровідника для випуску та підписування</summary>

**Супровідники.** Дочекайтеся, поки CI основної гілки, включно з тестами випуску, пройде на точному коміті-кандидаті, перш ніж створювати новий тег версії. Захистіть теги випуску від редагування та видалення в правилах репозиторію. Невдалий випуск потребує нового тегу, якщо його коміт змінюється. Щоб підписувати випуски, налаштуйте `RBU_SIGNING_PFX` (PFX у base64) і `RBU_SIGNING_PASSWORD` як секрети Actions. Установіть змінну репозиторію `RBU_REQUIRE_SIGNATURE=true`, щоб блокувати непідписані випуски. Підписування виконується лише для тегів. Видавець повторно перевіряє тег і порівнює дайджест кожного активу чернетки перед публікацією.

</details>

### Перевірка походження випуску

Порівняйте SHA-256 завантаження із записом для цього точного імені файлу в `SHA256SUMS.txt`. Збіг перевіряє локальну копію. Щоб перевірити походження збірки, перевірте атестацію щодо очікуваного репозиторію, робочого процесу та тегу версії. Підставте версію та ім'я файлу, які ви завантажили.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

Якщо перевірка не вдалася, зупиніться перед встановленням. Автоматичне оновлення приймає лише канал випусків цього проєкту. Перевірки Authenticode для встановлених засобів видалення відокремлені від походження випуску.

### Видалення та очищення

- **Встановлення Inno Setup:** видаліть RBU через Параметри Windows або запустіть засіб видалення з `/VERYSILENT /PURGEDATA` для тихого видалення, яке також прибирає збережені налаштування, історію, журнали, файли в карантині та резервні копії `.reg`. Це стосується лише профілю поточного користувача; машинні дані відновлення в `%ProgramData%\RBU-Recovery-v1` не видаляються — видаляйте вибрані пакети командою `rbu quarantine purge BATCH_ID --machine --yes` із сеансу з підвищеними правами.
- Якщо зареєстровано інше встановлення RBU або воно володіє командою Провідника чи маркером PATH, очищення зберігає спільні дані користувача. Лише засіб оновлення повертає покинуті сеанси оновлення.
- **Портативна версія / Scoop:** `rbu self-clean --dry-run` показує майбутні видалення. Запустіть `rbu self-clean --cache-only --yes`, щоб очистити кеші часу виконання RBU (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) та файли атомарного запису `.tmp` (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`), або `rbu self-clean --all --yes`, щоб також видалити всі збережені дані користувача RBU. `rbu self-clean --all` видаляє лише дані RBU поточного користувача; машинні пакети відновлення в `%ProgramData%\RBU-Recovery-v1` не видаляються — видаляйте вибрані пакети явно командою `rbu quarantine purge BATCH_ID --machine --yes` у сеансі з підвищеними правами.

## Швидкий старт

### GUI

Запустіть `rbu-gui.exe`. Використовуйте бічну панель для пошуку, фільтрування, групування або тегування програм, вибирайте все, що хочете видалити, у різних пошуках і натискайте **Видалити** (або **Видалити тихо** / **Примусове видалення**).

Відкрийте файл, папку або ярлик безпосередньо за допомогою `rbu-gui.exe --target-path <path>`, або перетягніть їх на `rbu-gui.exe`. Увімкніть меню **Видалити за допомогою RBU у Провіднику** для окремого користувача в **Налаштування → Інтеграція з Провідником Windows**.

| Сполучення клавіш | Дія |
| --- | --- |
| `Ctrl+F` | Фокус на полі пошуку |
| `F5` | Повторне сканування програм |
| `Ctrl+A` | Вибрати всі видимі програми |
| `Up` / `Down` / `Space` | Навігація рядками / перемикання прапорця (або захоплення активованого **Вікна призначення**) |
| `Delete` | Відкрити майстер видалення для вибраного |
| `Esc` | Скасувати **Вікно призначення** або закрити активне модальне вікно |

### CLI

Звичайні списки `.bcul` приймають щонайбільше 4,096 записів. Завеликі імпорти відхиляються повністю. Якщо назва неоднозначна, укажіть точний ідентифікатор встановленої програми. GUI виключає захищені програми з вибору пресетів.

Запустіть `rbu --help` або `rbu <command> --help`, щоб переглянути всі параметри.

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

Для портативних оновлень JSON повідомляє `handed_off: true`, коли допоміжний засіб запускається. CLI залишає `applied` рівним false, доки встановлення не можна буде підтвердити. Під час наступного `rbu update --check --json` значення `last_portable_result` показує останній зафіксований результат для цього встановлення, якщо він доступний.

**Коди виходу:** `0` успіх · `1` помилка/переривання · `2` помилка використання · `3` частковий успіх · `4` потрібне перезавантаження.

<details>
<summary>Технічний контракт CLI (перевірки підписів, команди Windows, міграція сценаріїв)</summary>

**Перевірки підписів.** Фонові перевірки GUI і `--verify-signatures` використовують офлайн-перевірку Authenticode, зокрема каталоги Windows. Статус JSON `valid` не включає перевірки відкликання; застаріле значення `valid_offline` читається як `valid`. Додайте `--verify-revocation`, щоб запросити перевірку відкликання ланцюжка Windows, яка може звертатися до центрів сертифікації. Успішні перевірки повідомляють `valid_with_revocation`. `unsigned` означає, що підпис не знайдено, а `unchecked` — що вердикт не отримано. Повторно проскануйте, якщо перевірений виконуваний файл змінився перед запуском.

**Команди Windows.** RBU запускає нативні засоби видалення EXE. Голі назви зіставляються лише з EXE у System32 або PATH. WinGet і Chocolatey потребують власних нативних виконуваних файлів. Встановлення Scoop, що мають лише обгортку CMD або PowerShell, пропускаються. Файли BAT, CMD, PS1 і MSI не можна запускати безпосередньо. Видалення MSI використовує msiexec.exe. Для довіреного власного хука явно вкажіть виконуваний файл інтерпретатора й перегляньте команду перед схваленням у майстрі.

**Міграція сценаріїв.** Перегляньте за допомогою `--dry-run`, потім замініть його на `--yes`, щоб дозволити `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge` або `self-clean`. Для відновлення HKLM з підвищеними правами використовуйте `rbu quarantine restore BATCH_ID --machine --yes`. Відсутнє підтвердження завершується з кодом 2 без запиту. Зберігайте однаковий режим для обох запусків. CLI за замовчуванням використовує `--quiet` і пропускає програми без тихої команди. Використовуйте `--interactive`, щоб запустити звичайний засіб видалення постачальника. Канали та `--json` впливають лише на вивід. Пропуски повертають код 3 навіть під час попереднього перегляду. Перегляньте `plan` і звіт про очищення перед запуском. Компоненти Windows потребують підвищення прав, а очищення під час перезавантаження також потребує прав адміністратора. Вимоги постачальників і активні блокування все ще можуть змінити результат.

</details>

<details>
<summary>Перевірка залишків і відновлення резервних копій автозапуску</summary>

Використовуйте пошук залишків, щоб шукати за назвою програми після її видалення.
Зніміть прапорець, щоб залишити певний файл. RBU пропускає папки, які не може
повністю перелічити. Використовуйте **Відкрити папку**, щоб переглянути їх у Провіднику. У командному рядку
`--remove-junk` зберігає дані програм, якщо не додати `--include-app-data`.
Порогове значення достовірності та перевірки спільних шляхів і далі діють.

Залишки особистих документів і файлів збережень позначені для перевірки, за замовчуванням не вибрані й пропускаються, якщо їх явно не вибрати. Таблиця CLI `scan-junk` позначає їх у стовпці `REVIEW` та пояснює причину в `REASON`.

Перш ніж видалити запис автозапуску, RBU зберігає копію в пакеті карантину
в `%LOCALAPPDATA%\rbu\quarantine` (або `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
для загальносистемних записів у сеансі з підвищеними правами). Якщо збереження
не вдалося, видалення зупиняється. Зберігайте ці пакети конфіденційними:
вони можуть містити аргументи команд і визначення завдань.

- Відновіть резервну копію автозапуску з **Історії** в GUI або через CLI:
  знайдіть ідентифікатор пакета командою `rbu quarantine list` і виконайте
  `rbu quarantine restore <BATCH_ID> --yes` (попередній перегляд — із `--dry-run`).
- Для загальносистемних записів, збережених із правами адміністратора, виконайте
  `rbu quarantine restore <BATCH_ID> --machine --yes` від імені адміністратора
  (попередній перегляд — із `--dry-run`).
- Відновлення повертає значення Run/RunOnce у початкове подання реєстру,
  заплановані завдання та файли/ярлики папки автозапуску без перезапису
  наявних записів.

</details>

## Збірка з вихідного коду

Потрібні Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK і PowerShell. Збірки інсталятора завантажують портативну копію Inno Setup 6.7.1 і перевіряють закріплену контрольну суму SHA-256 перед розпакуванням.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Використовуйте однакову ціль для компіляції та пакування. Для ARM64 замініть `x86_64` на `aarch64` як у потрійній цілі, так і в вихідній папці. Щоб зібрати пакунки випуску в `dist\`:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>Вимірювання кадрів</summary>

Запустіть два тести по 5,000 записів незалежно один від одного в тестовому профілі Windows. Кожен записує медіану 12 кадрів egui у безголовому режимі після прогріву. Вимірюйте піковий робочий набір пам'яті кожного тестового виконуваного файлу окремо. Результати включають підготовку розкладки та форм, але не враховують подання GPU.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

Живий журнал показує останні 1,024 повідомлень. Копіювання журналу експортує весь запуск.

</details>

---

<a id="license"></a>

## Ліцензія

Подвійне ліцензування на вибір: [MIT](../../LICENSE-MIT) або [Apache-2.0](../../LICENSE-APACHE).
