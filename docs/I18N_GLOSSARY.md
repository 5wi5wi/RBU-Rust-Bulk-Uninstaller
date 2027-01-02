# RBU GUI Localization Glossary

Scope: `crates/rbu-gui/src/i18n/*.rs` for the ten non-English locales
(`ar`, `fr`, `es`, `pt`, `ru`, `tr`, `hi`, `zh_cn`, `id`, `uk`). This glossary locks
the canonical wording for core RBU terms so every screen uses the same term.
It is a review aid, not a replacement for `en.rs`: English stays the source of
truth for meaning and placeholders.

## Canonical terms

| English term | ar | fr | es | pt | ru | tr | hi | zh_cn | id | uk |
|---|---|---|---|---|---|---|---|---|---|---|
| Quarantine | الحجر الصحي | Quarantaine | Cuarentena | Quarentena | Карантин | Karantina | क्वारंटीन | 隔离区 | Karantina | Карантин |
| Leftovers | البقايا | Résidus | Restos | Sobras | Остатки | Artıklar | अवशेष | 残留项 | Sisa | Залишки |
| Restore Point | نقطة استعادة | Point de restauration | Punto de restauración | Ponto de restauração | Точка восстановления | Geri yükleme noktası | पुनर्स्थापना बिंदु | 还原点 | Titik pemulihan | Точка відновлення |
| Force Uninstall | فرض إلغاء التثبيت | Désinstallation forcée | Desinstalación forzada | Desinstalação forçada | Принудительное удаление | Zorla kaldırma | बलपूर्वक अनइंस्टॉल | 强制卸载 | Hapus instalan paksa | Примусове видалення |
| Startup | بدء التشغيل | Démarrage | Inicio | Inicialização | Автозагрузка | Başlangıç | प्रारंभ | 启动项 | Startup | Автозапуск |
| Hidden | مخفي | Caché | Oculto | Oculto | Скрытый | Gizli | छिपा हुआ | 隐藏 | Tersembunyi | Прихований |
| Registry | سجل النظام | Registre | Registro | Registro | Реестр | Kayıt Defteri | रजिस्ट्री | 注册表 | Registri | Реєстр |
| Dry Run | تشغيل تجريبي | Exécution à blanc | Ejecución de prueba | Simulação | Пробный запуск | Deneme çalışması | ड्राई रन | 试运行 | Simulasi | Пробний запуск |
| Delete on Reboot | الحذف عند إعادة التشغيل | Suppression au redémarrage | Eliminación al reiniciar | Exclusão na reinicialização | Удаление при перезагрузке | Yeniden başlatmada silme | रीबूट पर हटाना | 重启时删除 | Hapus saat reboot | Видалення під час перезавантаження |
| Signed | موقّع | Signé | Firmado | Assinado | Подписано | İmzalı | हस्ताक्षरित | 已签名 | Ditandatangani | Підписано |
| Verified | تم التحقق منه | Vérifié | Verificado | Verificado | Проверено | Doğrulandı | सत्यापित | 已验证 | Terverifikasi | Перевірено |
| Orphaned | يتيم (التطبيقات اليتيمة) | Orphelin | Huérfano | Órfão | Осиротевший | Sahipsiz | अनाथ | 孤立 | Yatim piatu | Осиротілий |
| Protected | محمي | Protégé | Protegido | Protegido | Защищено | Korumalı | सुरक्षित | 已保护 | Dilindungi | Захищено |
| System Component | مكوّن النظام | Composant système | Componente del sistema | Componente do sistema | Системный компонент | Sistem bileşeni | सिस्टम घटक | 系统组件 | Komponen sistem | Системний компонент |
| Preset | إعداد مسبق | Préréglage | Preajuste | Predefinição | Пресет | Ön ayar | प्रीसेट | 预设 | Preset | Пресет |
| Backup | نسخة احتياطية | Sauvegarde | Copia de seguridad | Backup | Резервная копия | Yedek | बैकअप | 备份 | Cadangan | Резервна копія |
| Restore | استعادة | Restaurer | Restaurar | Restaurar | Восстановить | Geri yükle | पुनर्स्थापित करें | 恢复（还原点用“还原点”） | Pulihkan | Відновити |
| Purge | تطهير | Purger | Purgar | Limpar | Очистить | Temizle | साफ़ करें | 清除 | Bersihkan | Очистити |
| Inspector | المفتش | Inspecteur | Inspector | Inspetor | Инспектор | Denetçi | इंस्पेक्टर | 检查器 | Inspektur | Інспектор |
| Treemap | المخطط الهيكلي | Arborescence | Mapa de árbol | Mapa de árvore | Древовидная карта | Ağaç haritası | ट्रीमैप | 树形图 | Peta hierarki | Деревна карта |
| Bulk Uninstall | إلغاء التثبيت الجماعي | Désinstallation groupée | Desinstalación masiva | Desinstalação em massa | Массовое удаление | Toplu Kaldırma | बल्क अनइंस्टॉल | 批量卸载 | Hapus Instalan Massal | Масове видалення |
| Elevate / Run as Administrator | رفع الصلاحيات / التشغيل كمسؤول | Élever / Exécuter en tant qu'administrateur | Elevar / Ejecutar como administrador | Elevar / Executar como administrador | Повысить права / Запуск от имени администратора | Yükselt / Yönetici olarak çalıştır | अधिकार बढ़ाएँ / व्यवस्थापक के रूप में चलाएँ | 提升 / 以管理员身份运行 | Tingkatkan hak / Jalankan sebagai administrator | Підвищити права / Запуск від імені адміністратора |
| Filter | مرشحات (تصفية) | Filtres (Filtrer) | Filtros (Filtrar) | Filtros (Filtrar) | Фильтр (Фильтровать) | Filtre (Filtrele) | फ़िल्टर | 筛选器 | Filter | Фільтр (Фільтрувати) |
| Sort | فرز | Trier | Ordenar | Classificar | Сортировать | Sırala | क्रमबद्ध करें | 排序 | Urutkan | Сортувати |
| Group by | التجميع حسب | Grouper par | Agrupar por | Agrupar por | Группировать по | Gruplandırma ölçütü | इसके अनुसार समूहित करें | 分组依据 | Kelompokkan berdasarkan | Групувати за |

Inflect canonical nouns/verbs as the target grammar requires (case, gender,
plural, verb conjugation) but do not switch to a different synonym.

## Arabic/French follow-up locks (Phase 4B)

| English | ar | fr |
|---|---|---|
| Scan / Rescan | فحص / إعادة الفحص | analyser / Relancer l'analyse |
| Clear (filters, selections) | مسح | effacer |
| Exit code | خروج {code} | code {code} |
| Quirk | ملاحظة خاصة | Particularité |
| Package | الحزمة | Paquet |
| Portable mode & hooks | الوضع المحمول والخطافات | Mode portable et hooks |
| Silent / quiet | صامت / الوضع الصامت | Silencieux / Mode silencieux |
| Startup | بدء التشغيل | Démarrage |
| Filtered Footprint | المساحة المصفّاة | Empreinte filtrée |
| Item / items | عنصر / عناصر | élément / éléments |
| Shared protected registry | سجل نظام مشترك محمي | registre partagé protégé |
| Classic BCU row tinting | تلوين صف BCU الكلاسيكي | Coloration classique des lignes (BCU) |
| Bloatware tag | برامج غير ضرورية | Bloatware |

## Locale-specific pitfalls already seen in the catalogs

- **Arabic:** use `الحجر الصحي` for Quarantine, never `العزل`; leftovers are
  `البقايا` (never `بقايا طعام`, which means food scraps); use `المفتش` for
  Inspector (never the English word `Inspector`). `مسح` means Clear only;
  Scan/Rescan use `فحص`/`إعادة الفحص`. Write `نسخ الأمر`, not `انسخ كمد`;
  Quirk is `ملاحظة خاصة:` (not `خصوصية:`); the left rail is `الشريط الأيسر`
  (not `السكة اليسرى`); Quiet is `صامت` / `الوضع الصامت`; Startup is
  `بدء التشغيل` (not `التمهيد`); use `داخل سجل نظام مشترك محمي` (not
  `داخل تسجيل مشترك محمي`); Filtered Footprint is `المساحة المصفّاة`.
  Theme is `السمة` (Appearance stays `المظهر`); enabled is `مُفعّل` (never
  `ممكّن`); computer/machine is `الجهاز` (never `الآلة`); keep `Run`
  untranslated; avoid `عملية (عمليات)` placeholder plurals.
- **French:** "dry run" is `exécution à blanc`, never `à sec`; "File" in the
  leftovers table is `Fichier`, not `Déposer`; do not translate the Windows
  folder name `Common Files` or `Explorer` / `Regedit`. Leftovers are
  `Résidus`/`résidus` (never `Restes`/`restes`); UI items are
  `élément`/`éléments` (never `article`/`articles`); scan is `analyser`
  (never `numériser`); Quirk is `Particularité :`; Package is `Paquet`;
  Portable & Hooks is `Portable et hooks`; the Bloatware tag is
  `Bloatware`; buttons use the infinitive (`Sélectionner probables`).
  Keep the BCU and Web Search helpers short enough that the
  `Intégration de l'explorateur` checkbox stays fully visible, and never
  leave English words such as `off` in a French catalog.
- **Spanish:** Backup is `copia de seguridad` (not `respaldo`); removal is
  `eliminación` (never `quitación`); Blocked is `Bloqueado`; Owning app is
  `Aplicación asociada`; compact Force is `Forzar`; Web Search is `Búsqueda web`.
- **Portuguese:** System Component is `Componente do sistema` (the English
  word `System` is a leftover); inspect the `Classificar`/`Ordenar` split.
  Leftovers are `Sobras` (not `Resíduos` or `Restos`); Owning app is
  `Aplicativo associado`; compact Force is `Forçar`; Done is `Concluir`.
- **Russian:** buttons use the infinitive (`Найти остатки`, `Загрузить
  пресет`), not the imperative; Orphaned is `Осиротевший`, not `потерянный`.
  Computer/machine-wide is `Компьютер` (never `Машина`); Live log is
  `Журнал в реальном времени`; keep `Run` untranslated.
- **Turkish:** Inspector is `Denetçi` (not `Denetleyici` or English
  `Inspector`); Hidden is `Gizli` (not `Gizlenmiş` for the filter label).
  Do not pluralize nouns after numbers (`{count} uygulama`, `{count} dosya`,
  `{count} başlangıç öğesi`); Architecture is `Mimari`; compact Force is
  `Zorla`; Done is `Tamam`.
- **Hindi:** Force Uninstall uses `बलपूर्वक अनइंस्टॉल`; avoid mixing the
  Devanagari and transliterated forms for the same term. Exit code uses
  `एग्ज़िट`; Owning app is `संबंधित ऐप`; left rail is `बाईं पट्टी`; keep
  `Run` untranslated.
- **Chinese (Simplified):** System Component is `系统组件` (not `系统组成`);
  Inspector is `检查器` (not `Inspector`); Restore is `还原`. Live log is
  `实时日志`; Architecture is `架构`; Installer is `安装程序`; Package is
  `软件包`; Appearance is `外观`; Entry is `条目`; Owning app is `所属应用`;
  compact Force is `强制`.
- **Indonesian:** Orphaned is `Yatim piatu` (not `Tanpa induk`); Folder is
  `Folder` (not `Map`); Appearance is `Tampilan`; Explorer stays `Explorer`;
  item is `item` (not `barang`); uninstaller is `Penghapus instalan`; keep
  `Run` untranslated.
- **Ukrainian:** use `Кошик` for Recycle Bin (not `корзина`), `Залишки`
  (not `залишки їжі`), `Менеджер автозапуску` (not `менеджер стартапу`), and
  `Підписано`/`Перевірено` for Signed/Verified. Keep `засіб видалення` for
  uninstaller, `елемент` for item, `Тихий режим` for quiet/silent mode,
  `Зайве ПЗ` for Bloatware, and `Портативність і хуки` for Portable & Hooks.
  Use `Вимкнено` for Disabled, and keep the registry key `Run` untranslated
  in Startup source labels.

## Do Not Translate

Keep these tokens byte-for-byte in every locale: `RBU`,
`Rust Bulk Uninstaller`, `HKCU`, `HKLM`, `MSI`, `AppX`, `WinGet`, `Scoop`,
`Chocolatey`, `Steam`, `Epic`, `GOG`, `EA App`, `Ubisoft Connect`, `SHA-256`,
`UTF-16`, `.reg`, `.rbul`, `.bcul`, CLI flags, Windows paths and environment
variables, executable/script names such as `powershell.exe` and `*.ps1`, the
folder name `Common Files`, `Regedit`, and application/vendor names
(`Bing`, `Google`, `DuckDuckGo`, `Brave`, `Microsoft Store`, `Store/AppX`,
`Inno Setup`, `InstallShield`, `Squirrel`, `Burn`, `Run`, `RunOnce`).

## Non-negotiable checks

- Every `{name}` placeholder and protected token must match `en.rs` (the
  existing `translated_catalogs_match_english_placeholders` test). Newlines
  match `en.rs` except where an RTL locale needs an explicit paragraph break
  to keep wrapped line order (Arabic helpers split multi-sentence copy
  between sentences; see the BiDi note below).
- Do not remove, rename, or add `TextKey` variants; do not edit `en.rs`.
- Keep labels concise: Settings checkboxes and Wizard Leftovers labels must
  fit `960×600` and `1280×800` at 100–200% DPI for both themes.
- Arabic: keep bracket pairs clean, keep `·` segments in logical order, and
  never put an unmirrored Latin technical token at the start of an RTL run.
  Compose mixed-direction strings from raw pieces (`raw_t`/`fill_raw`) and
  apply `display_text` once to the finished string; never interpolate an
  already-compensated `fill`/`t` result into a raw line. egui wraps RTL
  paragraphs in visual glyph order, so multi-sentence Arabic helpers that
  must span rows need explicit `\n` paragraph breaks between sentences.
