<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>ألغِ تثبيت برامج Windows بشكل جماعي، ونظّف البقايا، وحافظ على نظافة جهازك.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>إعادة كتابة سريعة وأصلية بلغة Rust لـ Bulk Crap Uninstaller لنظامي Windows 10 و11 (x64 وArm64).</p>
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
    <strong>العربية</strong> ·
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

تُعدّ RBU إعادة كتابة مستقلة من الصفر بلغة Rust لـ [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller). وهي تُوزَّع كملفات ثنائية أصلية قائمة بذاتها (لا تتطلب .NET runtime، ولا WebView2، ولا خدمة خلفية، ولا بيانات تتبع) مع تطبيق سطح مكتب `egui` بأسلوب Fluent وواجهة CLI قابلة للبرمجة النصية تتشاركان محركًا واحدًا.

> [!NOTE]
> استُلهم RBU من BCU، لكنه غير تابع لـ Klocman أو مشروع BCU وغير معتمد منهما.

## لقطات الشاشة

| داكن | فاتح |
| --- | --- |
| ![سمة RBU الداكنة](../../assets/screenshot-dark.png) | ![سمة RBU الفاتحة](../../assets/screenshot-light.png) |

<details>
<summary>شاشات إضافية (مدير بدء التشغيل، البقايا، الإعدادات)</summary>

| مدير بدء التشغيل | البقايا في المعالج | الإعدادات |
| --- | --- | --- |
| ![مدير بدء التشغيل](../../assets/screenshot-startup-dark.png) | ![البقايا في المعالج](../../assets/screenshot-leftovers-dark.png) | ![الإعدادات](../../assets/screenshot-settings-dark.png) |

</details>

### مقارنة RBU مع BCU

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## أبرز المزايا

- **واجهة رسومية بـ 11 لغة:** تبديل فوري بلا اعتماديات بين English، Українська، 简体中文، Türkçe، हिन्दी، Español، العربية، Français، Português، Bahasa Indonesia، Русский، مع خطوط بديلة للنصوص ودعم العربية للاتجاه من اليمين إلى اليسار.
- **اكتشاف متوازٍ من 14 مصدرًا:** سجل النظام (HKLM/HKCU بنسختي 32 و64 بت)، وMSI، وStore/MSIX، وWinGet، وScoop، وChocolatey، وSteam، وEpic، وGOG، وEA App، وUbisoft Connect، والتطبيقات اليتيمة، ومجلدات محمولة مخصصة — إضافةً إلى ميزات Windows وتحديثاته، بشكل اختياري.
- **واجهة Fluent عصرية:** تخطيط من أربع مناطق، ومدير بدء التشغيل، وجدول افتراضي مجمّع، والمخطط الهيكلي لمساحة القرص، والمفتش المنزلق من الجانب، وبحث مرتّب حسب الأولوية، وسمات داكنة/فاتحة/النظام بلا وميض.
- **إلغاء التثبيت الجماعي والفرض الذكي:** ترتيب تفاعلي أولًا، وتشغيل متوازٍ اختياري لعمليات إلغاء التثبيت غير المعتمدة على MSI، وفحوصات خروج تراعي Chromium، وخطافات قبلية وبعدية، و**إعادة المحاولة** / **إنهاء العملية المتعطلة**، و**فرض إلغاء التثبيت** لأدوات إلغاء التثبيت المعطوبة.
- **تنظيف آمن للبقايا والحجر الصحي:** تنظيف للملفات وسجل النظام مُقيَّم بدرجة ثقة مع ضوابط للمراجعة، وحجر صحي تم التحقق منه بـ SHA-256، واستخدام سلة المحذوفات كبديل، ونسخ احتياطية `.reg` مصادق عليها.
- **تصنيف سريع وأدوات متقدمة:** فحوصات التوقيع، وذاكرة تخزين مؤقت لاستخدام القرص، والتحديد عبر عمليات البحث، والوسوم، ومطابقة **نافذة الهدف**، وإعدادات مسبقة `.rbul`/`.bcul`، وقائمة سياق في المستكشف، وسجل إلغاء التثبيت، وتحديثات تم التحقق منها.

## السلامة أولًا

اقرأ [إرشادات الإبلاغ الخاصة](../../SECURITY.md) قبل مشاركة التفاصيل الحساسة. وللإصلاحات العادية، راجع [دليل المساهمة](../../CONTRIBUTING.md).

- **يبدأ بلا رفع صلاحيات** بحكم التصميم — لا ترفع الصلاحيات إلا عند إزالة التطبيقات المشتركة بين جميع المستخدمين، أو مفاتيح HKLM، أو إنشاء نقاط استعادة. الخيار الاختياري **الإعدادات → عام → قم دائمًا بالتشغيل كمسؤول** يطلب UAC عند فتح الواجهة الرسومية؛ والإلغاء يواصل التشغيل بلا رفع صلاحيات.
- **الحجر الصحي:** استعد بنفس الحساب ونفس مستوى رفع الصلاحيات. تستخدم الجلسات العادية `%LOCALAPPDATA%\rbu\quarantine` لبيانات المستخدم. وتستخدم الجلسات المرفوعة الصلاحيات `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. لا يمكن استعادة دفعات المستخدم القديمة برفع الصلاحيات. يتطلب التنظيف عبر وحدات التخزين نقلًا مؤكدًا إلى سلة المحذوفات. لا تؤدي `/PURGEDATA` أو `rbu self-clean --all` إلى إزالة بيانات استرداد الجهاز ضمن `%ProgramData%\RBU-Recovery-v1\<SID>` أبدًا؛ احذف دفعة جهاز محددة صراحةً باستخدام `rbu quarantine purge BATCH_ID --machine --yes` في جلسة مرفوعة الصلاحيات.
- **نسخ احتياطية لسجل النظام:** استعد HKCU دون رفع الصلاحيات. أما HKLM فاعرض الدفعة كمسؤول وأكّد باستخدام `rbu quarantine restore BATCH_ID --machine --yes`. تحافظ الاستعادة على عرض سجل النظام وتتخطى القيم المتطابقة. وعند تعارض القيم تتم استعادة الملف المتأثر.
- **ضوابط حماية صارمة:** قائمة حظر لمسارات النظام، وحماية للبقايا المشتركة، وحمايات ضد الأسماء العامة، وحظر صارم لفرض إلغاء التثبيت على العناصر المحمية، وعناصر النظام، وStore/AppX، ومشغّلات الألعاب، وMSI، وعناصر جذر النظام.
- **أمان الذاكرة:** تفرض `rbu-core` و`rbu-cli` و`rbu-gui` القيد `#![forbid(unsafe_code)]`؛ وتُعزل جميع استدعاءات FFI الخاصة بـ Win32/WinRT في `rbu-win32`.
<a id="installation"></a>

## التثبيت

نزّل أحدث إصدار من [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| المنصة | المثبّت | ملف ZIP محمول |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **المثبّت:** يدعم التثبيت لكل مستخدم (بلا صلاحيات مسؤول) أو لجميع المستخدمين، واختصارات اختيارية، وإضافة `rbu` إلى `PATH`.
- **الوضع المحمول:** فُكّ الضغط وشغّل `rbu-gui.exe` أو `rbu.exe`.
- **التحديثات:** يتحقق التثبيت التلقائي من SHA-256، ويحاول التحقق من إثبات بناء GitHub لسير عمل الإصدار والوسم المطابقين تمامًا باستخدام GitHub CLI في مجلد Program Files القياسي. من دون `RBU_REQUIRE_ATTESTATION=1`، يتخطى غياب GitHub CLI أو عدم مصادقته خطوة الإثبات مع تحذير. وإذا فشل التحقق من الإثبات، أو غاب GitHub CLI أو لم تتم مصادقته عند ضبط `RBU_REQUIRE_ATTESTATION=1`، يُرفض التحديث.

> [!WARNING]
> توقيع Authenticode اختياري. قد يُنبّه Windows SmartScreen بشأن عمليات البناء غير الموقّعة. يكشف مجموع التحقق عن أي تغيير في الملف. تحقّق من المنشأ عبر الإثبات أدناه.

<details>
<summary>قائمة تحقق الإصدار والتوقيع للمشرفين</summary>

**للمشرفين.** انتظر نجاح تشغيل CI على الفرع الرئيسي، بما في ذلك اختبارات الإصدار، على التزام المرشّح نفسه قبل إنشاء وسم إصدار جديد. احمِ وسوم الإصدار من التعديل والحذف في قواعد المستودع. وأي إصدار فاشل يحتاج إلى وسم جديد إذا تغيّر التزامه. لتوقيع الإصدارات، اضبط `RBU_SIGNING_PFX` (ملف PFX بترميز base64) و`RBU_SIGNING_PASSWORD` كأسرار في Actions. واضبط متغير المستودع `RBU_REQUIRE_SIGNATURE=true` لمنع الإصدارات غير الموقّعة. لا يجري التوقيع إلا لوسوم الإصدارات. ويتحقق الناشر من الوسم مرة أخرى ويقارن بصمة كل أصل من أصول المسودة قبل النشر.

</details>

### التحقق من منشأ الإصدار

قارن قيمة SHA-256 للملف الذي نزّلته بالمدخل الخاص باسم الملف الدقيق في `SHA256SUMS.txt`. وتتحقق المطابقة من النسخة المحلية. وللتحقق من منشأ البناء، تحقّق من الإثبات مقابل المستودع وسير العمل ووسم الإصدار المتوقع. استبدل الإصدار واسم الملف اللذين نزّلتهما.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

إذا فشل التحقق، توقّف قبل التثبيت. لا يقبل المحدّث التلقائي إلا قناة إصدارات هذا المشروع. وفحوصات Authenticode على أدوات إلغاء التثبيت المثبّتة منفصلة عن منشأ الإصدار.

### إلغاء التثبيت والتنظيف

- **تثبيت Inno Setup:** ألغِ تثبيت RBU من إعدادات Windows، أو شغّل أداة إلغاء التثبيت مع `/VERYSILENT /PURGEDATA` لإلغاء تثبيت صامت يزيل أيضًا الإعدادات المحفوظة، وسجل إلغاء التثبيت، والسجلات، وملفات الحجر الصحي، والنسخ الاحتياطية `.reg`. ينطبق هذا على ملف تعريف المستخدم الحالي فقط؛ لا تتم إزالة بيانات استرداد الجهاز ضمن `%ProgramData%\RBU-Recovery-v1` — احذف الدفعات المحددة باستخدام `rbu quarantine purge BATCH_ID --machine --yes` من جلسة مرفوعة الصلاحيات.
- عندما يكون تثبيت آخر من RBU مسجّلًا أو يملك أمرًا في المستكشف أو علامة PATH، يحافظ التنظيف على البيانات المشتركة للمستخدم. المحدّث وحده يستعيد جلسات التحديث المتروكة.
- **الوضع المحمول / Scoop:** لمعاينة عمليات الإزالة، شغّل `rbu self-clean --dry-run`. شغّل `rbu self-clean --cache-only --yes` لمسح ذاكرة التخزين المؤقت لوقت التشغيل في RBU (`sig-cache.v1` و`sig-cache.v2` و`storage-cache.json`) وملفات `.tmp` للكتابة الذرية (`storage-cache.json.tmp` و`gui-state.json.tmp` و`uninstall-history.json.tmp`)، أو `rbu self-clean --all --yes` لإزالة كل بيانات المستخدم المحفوظة لـ RBU أيضًا. `rbu self-clean --all` يزيل بيانات RBU للمستخدم الحالي فقط؛ لا تتم إزالة دفعات استرداد الجهاز ضمن `%ProgramData%\RBU-Recovery-v1` — احذف الدفعات المحددة صراحةً باستخدام `rbu quarantine purge BATCH_ID --machine --yes` في جلسة مرفوعة الصلاحيات.

## البدء السريع

### الواجهة الرسومية

شغّل `rbu-gui.exe`. استخدم الشريط الجانبي للبحث عن التطبيقات أو تصفيتها أو تجميعها أو وسمها، وحدّد كل ما تريد إزالته عبر عمليات البحث، ثم انقر **إلغاء التثبيت** (أو **إلغاء التثبيت الصامت** / **فرض إلغاء التثبيت**).

افتح ملفًا أو مجلدًا أو اختصارًا مباشرةً باستخدام `rbu-gui.exe --target-path <path>`، أو أفلته على `rbu-gui.exe`. فعّل قائمة **إلغاء التثبيت باستخدام RBU في المستكشف** لكل مستخدم من **الإعدادات → تكامل المستكشف**.

| الاختصار | الإجراء |
| --- | --- |
| `Ctrl+F` | التركيز على البحث |
| `F5` | إعادة فحص التطبيقات |
| `Ctrl+A` | تحديد كل التطبيقات الظاهرة |
| `Up` / `Down` / `Space` | التنقل بين الصفوف / تبديل مربع الاختيار (أو التقاط **نافذة الهدف** الجاهزة) |
| `Delete` | فتح معالج إلغاء التثبيت للتحديد الحالي |
| `Esc` | إلغاء **نافذة الهدف** أو إغلاق الحوار النشط |

### سطر الأوامر (CLI)

تقبل قوائم `.bcul` العادية 4,096 مدخلًا كحد أقصى. وتفشل عمليات الاستيراد الأكبر حجمًا بالكامل. قدّم معرّفًا دقيقًا للتطبيق المثبّت عندما يكون الاسم غامضًا. وتستبعد الواجهة الرسومية التطبيقات المحمية من اختيارات الإعدادات المسبقة.

شغّل `rbu --help` أو `rbu <command> --help` لعرض الخيارات الكاملة.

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

في التحديثات المحمولة، يُبلِغ JSON عن `handed_off: true` عند بدء المساعد. وتُبقي CLI القيمة `applied` على false إلى أن يتسنّى تأكيد التثبيت. وعند تشغيل `rbu update --check --json` لاحقًا، يُظهر `last_portable_result` آخر نتيجة مسجّلة لذلك التثبيت، إن وُجدت.

**رموز الخروج:** `0` نجاح · `1` فشل/إحباط · `2` خطأ في الاستخدام · `3` نجاح جزئي · `4` يلزم إعادة التشغيل.

<details>
<summary>العقد التقني لواجهة CLI (فحوصات التوقيع، أوامر Windows، ترحيل البرامج النصية)</summary>

**فحوصات التوقيع.** تستخدم فحوصات الخلفية في الواجهة الرسومية و`--verify-signatures` التحقق دون اتصال من Authenticode، بما في ذلك كتالوجات Windows. ولا تتضمن حالة JSON `valid` فحوصات الإلغاء؛ وتُقرأ القيمة القديمة `valid_offline` على أنها `valid`. أضف `--verify-revocation` لطلب فحوصات إلغاء سلسلة الشهادات في Windows، والتي قد تتصل بجهات إصدار الشهادات. وتُبلِغ الفحوصات الناجحة عن `valid_with_revocation`. تعني `unsigned` عدم العثور على توقيع، بينما تعني `unchecked` عدم الحصول على حكم. أعد الفحص إذا تغيّر ملف تنفيذي تم فحصه قبل تشغيله.

**أوامر Windows.** يشغّل RBU أدوات إلغاء التثبيت الأصلية من نوع EXE. لا تُحلّ الأسماء المجرّدة إلا إلى ملف EXE في System32 أو PATH. وتتطلب WinGet وChocolatey ملفيهما التنفيذيين الأصليين. وتُتخطّى تثبيتات Scoop التي تتوفر فقط على غلاف CMD أو PowerShell. ولا يمكن تشغيل ملفات BAT وCMD وPS1 وMSI مباشرةً. وتُستخدم msiexec.exe في إزالات MSI. أما الخطاف المخصص الموثوق، فحدّد له ملف EXE خاصًا بمفسّر صراحةً وراجع الأمر قبل الموافقة عليه في المعالج.

**ترحيل البرامج النصية.** راجع المعاينة باستخدام `--dry-run`، ثم استبدلها بـ `--yes` للسماح بـ `uninstall` و`startup enable/disable/delete` و`dead-registry` و`program-files --remove` و`quarantine restore/purge` أو `self-clean`. استخدم `rbu quarantine restore BATCH_ID --machine --yes` لاستعادة HKLM برفع الصلاحيات. غياب التأكيد يؤدي إلى الخروج بالرمز 2 دون مطالبة. أبقِ الوضع نفسه في التشغيلين. تعتمد CLI الوضع `--quiet` افتراضيًا وتتخطى التطبيقات التي لا تحمل أمرًا صامتًا. استخدم `--interactive` لتشغيل أداة إلغاء التثبيت المعتادة لدى المورّد. لا تؤثر الأنابيب و`--json` إلا في المخرجات. وتعيد عمليات التخطي الرمز 3 حتى أثناء المعاينة. راجع `plan` وتقرير التنظيف قبل التشغيل. تحتاج مكونات Windows إلى رفع الصلاحيات، كما يحتاج تنظيف ما بعد إعادة التشغيل إلى صلاحيات المسؤول. وقد تغيّر متطلبات المورّد والأقفال النشطة النتيجة مع ذلك.

</details>

<details>
<summary>مراجعة البقايا واستعادة النسخ الاحتياطية لبدء التشغيل</summary>

استخدم أداة البحث عن البقايا للبحث باسم التطبيق بعد اختفاء التطبيق.
امسح مربع الاختيار للإبقاء على ملف معيّن. يتخطى RBU المجلدات التي لا يستطيع
سرد محتوياتها بالكامل. استخدم **افتح المجلد** لفحصها في المستكشف. وعلى سطر الأوامر،
يُبقي `--remove-junk` بيانات التطبيق ما لم تضف `--include-app-data`.
ويظل حدّ الثقة وفحوصات المسارات المشتركة ساريين.

تُوسَم بقايا المستندات الشخصية وملفات الحفظ للمراجعة، وتكون غير محدّدة افتراضيًا، وتُتخطّى ما لم تُحدَّد صراحةً. ويشير جدول `scan-junk` في CLI إليها في العمود `REVIEW`، ويوضح السبب في `REASON`.

قبل إزالة أي مدخل بدء تشغيل، يحفظ RBU نسخة في دفعة حجر صحي ضمن
`%LOCALAPPDATA%\rbu\quarantine` (أو `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
لمدخلات الجهاز بالكامل في جلسة مرفوعة الصلاحيات). وتتوقف الإزالة إذا فشل الحفظ.
احتفظ بهذه الدفعات سرية، فقد تحتوي على وسائط أوامر وتعريفات مهام.

- استعد نسخة بدء التشغيل الاحتياطية من **السجل** في الواجهة الرسومية، أو عبر CLI
  بإيجاد معرّف الدفعة بواسطة `rbu quarantine list` ثم تشغيل
  `rbu quarantine restore <BATCH_ID> --yes` (عاين أولاً باستخدام `--dry-run`).
- لمدخلات بدء التشغيل على مستوى الجهاز المحفوظة في جلسة مرفوعة الصلاحيات، شغّل
  `rbu quarantine restore <BATCH_ID> --machine --yes` كمسؤول
  (عاين أولاً باستخدام `--dry-run`).
- تعيد الاستعادة قيم Run/RunOnce إلى عرض السجل الأصلي، أو المهام المجدولة،
  أو ملفات واختصارات مجلد بدء التشغيل دون الكتابة فوق المدخلات الموجودة.

</details>

## البناء من المصدر

يتطلب Windows 10/11، وRust 1.92+ (MSVC)، وVisual Studio 2022 C++ Build Tools + Windows SDK، وPowerShell. وتنزّل عمليات بناء المثبّت نسخة محمولة من Inno Setup 6.7.1 وتتحقق من قيمة SHA-256 المثبّتة قبل فك الضغط.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

استخدم الهدف نفسه للترجمة والتغليف. وفي ARM64، استبدل `x86_64` بـ `aarch64` في كلٍّ من هدف البناء الثلاثي ومجلد المصدر. لبناء حزم الإصدار في `dist\`:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>قياسات الإطارات</summary>

شغّل فحصي 5,000 مدخل بشكل مستقل في ملف تعريف اختبار Windows. ويسجّل كل منهما القيمة الوسيطة لـ 12 إطارًا من إطارات egui بلا واجهة بعد التسخين. وقِس ذروة مجموعة العمل لكل ملف تنفيذي اختبار على حدة. وتتضمن النتائج إعداد التخطيط والأشكال، مع استبعاد عرض GPU.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

يعرض السجل المباشر أحدث 1,024 رسالة. وتصدّر وظيفة "نسخ السجل" التشغيل بأكمله.

</details>

---
<a id="license"></a>

## الترخيص

مرخّص بترخيص مزدوج بموجب [MIT](../../LICENSE-MIT) أو [Apache-2.0](../../LICENSE-APACHE)، حسب اختيارك.
