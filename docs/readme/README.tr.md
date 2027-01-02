<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Windows yazılımlarını toplu kaldırın, artıkları temizleyin ve PC'nizi temiz tutun.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Windows 10 ve 11 (x64 &amp; Arm64) için Bulk Crap Uninstaller'ın hızlı, yerel Rust yeniden yazımı.</p>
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
    <strong>Türkçe</strong> ·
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

RBU, [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller) projesinin bağımsız, temiz oda (clean-room) yaklaşımıyla yapılmış bir Rust yeniden yazımıdır. Kendi kendine yeten yerel ikili dosyalar olarak gelir (.NET çalışma zamanı yok, WebView2 yok, arka plan hizmeti yok, telemetri yok); Fluent tarzı bir `egui` masaüstü uygulaması ve aynı motoru paylaşan komut dosyalanabilir bir CLI sunar.

> [!NOTE]
> RBU, BCU'dan esinlenmiştir; ancak Klocman veya BCU projesiyle bağlantılı değildir ve onlar tarafından onaylanmamıştır.

## Ekran Görüntüleri

| Koyu | Açık |
| --- | --- |
| ![RBU Koyu Tema](../../assets/screenshot-dark.png) | ![RBU Açık Tema](../../assets/screenshot-light.png) |

<details>
<summary>Diğer ekranlar (Başlangıç Yöneticisi, Artıklar, Ayarlar)</summary>

| Başlangıç Yöneticisi | Sihirbaz Artıkları | Ayarlar |
| --- | --- | --- |
| ![Başlangıç Yöneticisi](../../assets/screenshot-startup-dark.png) | ![Sihirbaz Artıkları](../../assets/screenshot-leftovers-dark.png) | ![Ayarlar](../../assets/screenshot-settings-dark.png) |

</details>

### RBU ile BCU karşılaştırması

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Öne Çıkanlar

- **11 dil destekli GUI:** İngilizce, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia ve Русский dilleri arasında sıfır bağımlılıkla canlı geçiş; betik yazı tipi geri dönüşleri ve Arapça RTL desteği.
- **14 kaynaktan paralel keşif:** Kayıt Defteri (HKLM/HKCU 32 ve 64 bit), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, sahipsiz uygulamalar ve özel taşınabilir klasörler; ayrıca isteğe bağlı Windows özellikleri ve güncellemeleri.
- **Modern Fluent arayüz:** Dört bölgeli düzen, Başlangıç Yöneticisi, gruplanmış sanallaştırılmış tablo, disk alanı ağaç haritası, yandan açılan Denetçi, sıralamalı arama ve titremesiz Koyu/Açık/Sistem temaları.
- **Akıllı Toplu Kaldırma ve Zorla Kaldır:** Etkileşimli kaldırıcıları önceleyen sıralama, isteğe bağlı paralel MSI dışı çalıştırmalar, Chromium'u dikkate alan çıkış denetimleri, önceki/sonraki kancalar, **Yeniden dene** / **Takılanı sonlandır** ve bozuk kaldırma araçları için **Zorla Kaldır**.
- **Güvenli Artık ve Karantina Temizliği:** İnceleme güvenlik önlemleri eşliğinde güven puanına dayalı dosya ve Kayıt Defteri temizliği, SHA-256 ile doğrulanmış karantina, Geri Dönüşüm Kutusu'na geri dönüş ve kimlik doğrulamalı `.reg` yedekleri.
- **Hızlı Triyaj ve Güçlü Araçlar:** İmza denetimleri, disk kullanımı önbelleği, aramalar arası seçim, etiketler, **Hedef Pencere** eşleştirmesi, `.rbul`/`.bcul` ön ayarları, Explorer bağlam menüsü, kaldırma geçmişi ve doğrulanmış güncellemeler.

## Önce Güvenlik

Hassas ayrıntıları paylaşmadan önce [özel bildirim yönergelerini](../../SECURITY.md) okuyun. Olağan düzeltmeler için [katkı rehberine](../../CONTRIBUTING.md) bakın.

- **Yükseltilmeden başlar:** Tasarım gereği bu şekilde çalışır; yalnızca tüm kullanıcılara yönelik uygulamaları kaldırırken, HKLM anahtarlarını silerken veya geri yükleme noktası oluştururken yükseltin. İsteğe bağlı **Ayarlar → Genel → Her zaman yönetici olarak başlat** seçeneği, GUI açıldığında UAC ister; iptal edilirse uygulama yükseltilmeden devam eder.
- **Karantina:** Aynı hesapla ve aynı yükseltme düzeyiyle geri yükleyin. Normal oturumlar kullanıcı verileri için `%LOCALAPPDATA%\rbu\quarantine` kullanır. Yükseltilmiş oturumlar `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine` kullanır. Eski kullanıcı toplu işlemleri yükseltmeyle geri yüklenemez. Birimler arası temizlik, Geri Dönüşüm Kutusu'na onaylı bir aktarım gerektirir. `%ProgramData%\RBU-Recovery-v1\<SID>` altındaki makine kurtarma verileri `/PURGEDATA` veya `rbu self-clean --all` tarafından hiçbir zaman kaldırılmaz; seçili makine grubunu yükseltilmiş bir oturumda açıkça `rbu quarantine purge BATCH_ID --machine --yes` ile temizleyin.
- **Kayıt Defteri yedekleri:** HKCU'yu yükseltme olmadan geri yükleyin. HKLM için toplu işlemi yönetici olarak önizleyin ve `rbu quarantine restore BATCH_ID --machine --yes` ile onaylayın. Geri yükleme, Kayıt Defteri görünümünü korur ve aynı değerleri atlar. Çakışan değerler, etkilenen dosyayı geri alır.
- **Sıkı güvenlik önlemleri:** Sistem yolu kara listesi, paylaşılan artık koruması, genel ad korumaları ve Korumalı, sistem, Store/AppX, oyun başlatıcı, MSI ve sistem kökü girdileri için sıkı Zorla Kaldır engelleri.
- **Bellek güvenliği:** `rbu-core`, `rbu-cli` ve `rbu-gui`, `#![forbid(unsafe_code)]` kuralını zorunlu kılar; tüm Win32/WinRT FFI çağrıları `rbu-win32` içinde yalıtılmıştır.

<a id="installation"></a>

## Kurulum
En son sürümü [GitHub Sürümleri](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest) sayfasından indirin:

| Platform | Yükleyici | Taşınabilir ZIP |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Yükleyici:** Kullanıcı başına (yönetici gerekmez) veya tüm kullanıcılar için kurulumu, isteğe bağlı kısayolları ve `rbu` komutunu `PATH` öğesine eklemeyi destekler.
- **Taşınabilir:** Arşivi çıkarın ve `rbu-gui.exe` veya `rbu.exe` dosyasını çalıştırın.
- **Güncellemeler:** Otomatik kurulum SHA-256'yı denetler ve standart Program Files dizinindeki GitHub CLI ile tam sürüm iş akışı ve etiketi için GitHub derleme onayını doğrulamayı dener. `RBU_REQUIRE_ATTESTATION=1` tanımlı değilse, CLI eksik veya kimliği doğrulanmamışsa onay adımı bir uyarıyla atlanır. Onay doğrulaması başarısız olursa veya `RBU_REQUIRE_ATTESTATION=1` iken CLI eksik ya da kimliği doğrulanmamışsa güncelleme reddedilir.

> [!WARNING]
> Authenticode ile imzalama isteğe bağlıdır. Windows SmartScreen imzasız derlemeler konusunda uyarı verebilir. Sağlama toplamı dosya değişikliklerini algılar. Kaynağı aşağıdaki onay kaydıyla doğrulayın.

<details>
<summary>Bakımcı sürüm ve imzalama denetim listesi</summary>

**Bakımcılar.** Yeni bir sürüm etiketi oluşturmadan önce, sürüm testleri de dahil olmak üzere ana dal CI çalışmasının tam aday commit'inde geçmesini bekleyin. Depo kurallarında sürüm etiketlerini düzenlemeye ve silmeye karşı koruyun. Başarısız bir sürümün commit'i değişirse yeni bir etiket gerekir. Sürümleri imzalamak için `RBU_SIGNING_PFX` (base64 PFX) ve `RBU_SIGNING_PASSWORD` değerlerini Actions gizli anahtarları olarak yapılandırın. İmzasız sürümleri engellemek için `RBU_REQUIRE_SIGNATURE=true` depo değişkenini ayarlayın. İmzalama yalnızca etiketler için çalışır. Yayımcı, yayımdan önce etiketi yeniden denetler ve her taslak varlığın özetini karşılaştırır.

</details>

### Sürüm kaynağını doğrulayın

İndirdiğiniz dosyanın SHA-256 değerini `SHA256SUMS.txt` içindeki tam olarak o dosya adına ait girişle karşılaştırın. Eşleşme, yerel kopyayı doğrular. Derlemenin kaynağını denetlemek için onay kaydını beklenen depo, iş akışı ve sürüm etiketine göre doğrulayın. İndirdiğiniz sürüm ve dosya adını yerine koyun.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

Doğrulama başarısız olursa kurulumdan önce durun. Otomatik güncelleyici yalnızca bu projenin sürüm kanalını kabul eder. Kurulu uygulamaların kaldırıcıları üzerindeki Authenticode denetimleri, sürüm kaynağı doğrulamasından ayrıdır.

### Kaldırma ve temizlik

- **Inno Setup kurulumu:** RBU'yu Windows Ayarları'ndan kaldırın veya kayıtlı ayarları, geçmişi, günlükleri, karantinadaki dosyaları ve `.reg` yedeklerini de kaldıran sessiz bir kaldırma için kaldırıcıyı `/VERYSILENT /PURGEDATA` ile çalıştırın. Bu yalnızca geçerli kullanıcı profilini kapsar; `%ProgramData%\RBU-Recovery-v1` altındaki makine kurtarma verileri kaldırılmaz—seçili grupları yükseltilmiş bir oturumdan `rbu quarantine purge BATCH_ID --machine --yes` ile silin.
- Başka bir RBU kurulumu kayıtlıysa veya bir Explorer komutunun ya da PATH işaretçisinin sahibiyse, temizlik paylaşılan kullanıcı verilerini korur. Yalnızca güncelleyici terk edilmiş güncelleme oturumlarını geri kazanır.
- **Taşınabilir / Scoop:** `rbu self-clean --dry-run` bir deneme çalışmasıyla kaldırılacakları önizler. RBU çalışma zamanı önbelleklerini (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) ve atomik yazma `.tmp` dosyalarını (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`) temizlemek için `rbu self-clean --cache-only --yes`, kayıtlı tüm RBU kullanıcı verilerini de silmek için `rbu self-clean --all --yes` komutunu çalıştırın. `rbu self-clean --all` yalnızca geçerli kullanıcının RBU verilerini kaldırır; `%ProgramData%\RBU-Recovery-v1` altındaki makine kurtarma grupları kaldırılmaz—seçili grupları yükseltilmiş bir oturumda açıkça `rbu quarantine purge BATCH_ID --machine --yes` ile temizleyin.

## Hızlı Başlangıç

### GUI

`rbu-gui.exe` dosyasını çalıştırın. Kenar çubuğunu kullanarak uygulamalarda arama yapın, filtreleyin, gruplayın veya etiketleyin; aramalar arasında kaldırmak istediğiniz her şeyi seçin ve **Kaldır** (veya **Sessizce kaldır** / **Zorla Kaldır**) düğmesine tıklayın.

Bir dosya, klasör veya kısayolu doğrudan `rbu-gui.exe --target-path <path>` ile açın ya da `rbu-gui.exe` üzerine bırakın. Kullanıcı başına **Explorer'da RBU ile kaldır** menüsünü **Ayarlar → Explorer entegrasyonu** bölümünden etkinleştirin.

| Kısayol tuşu | Eylem |
| --- | --- |
| `Ctrl+F` | Aramaya odaklan |
| `F5` | Uygulamaları yeniden tara |
| `Ctrl+A` | Görünen tüm uygulamaları seç |
| `Up` / `Down` / `Space` | Satırlarda gezin / onay kutusunu değiştir (veya etkinleştirilmiş **Hedef Pencere**'yi yakala) |
| `Delete` | Seçim için kaldırma sihirbazını aç |
| `Esc` | **Hedef Pencere**'yi iptal et veya açık modal pencereyi kapat |

### CLI

Düz `.bcul` listeleri en fazla 4.096 giriş kabul eder. Boyut sınırını aşan içe aktarımlar bir bütün olarak başarısız olur. Bir ad belirsizse tam kurulu uygulama kimliğini belirtin. GUI, korumalı uygulamaları ön ayar seçimlerinden çıkarır.

Tüm seçenekler için `rbu --help` veya `rbu <command> --help` komutunu çalıştırın.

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

Taşınabilir güncellemelerde, yardımcı başlatıldığında JSON `handed_off: true` bildirir. Kurulum doğrulanana kadar CLI `applied` değerini false olarak bırakır. Sonraki bir `rbu update --check --json` çalıştırmasında `last_portable_result`, varsa o kurulum için kaydedilen son sonucu gösterir.

**Çıkış kodları:** `0` başarılı · `1` başarısız/iptal edildi · `2` kullanım hatası · `3` kısmi başarı · `4` yeniden başlatma gerekli.

<details>
<summary>CLI teknik sözleşmesi (imza denetimleri, Windows komutları, komut dosyası geçişi)</summary>

**İmza denetimleri.** GUI arka plan denetimleri ve `--verify-signatures`, Windows katalogları dahil çevrimdışı Authenticode doğrulaması kullanır. JSON durumu `valid`, iptal denetimlerini hariç tutar; eski `valid_offline` değeri `valid` olarak okunur. Windows zincir iptal denetimlerini istemek için `--verify-revocation` ekleyin; bu denetimler sertifika yetkilileriyle iletişim kurabilir. Başarılı denetimler `valid_with_revocation` bildirir. `unsigned` imza bulunamadığı, `unchecked` ise bir karara varılamadığı anlamına gelir. Denetlenen bir yürütülebilir dosya başlatmadan önce değişirse yeniden tarayın.

**Windows komutları.** RBU yerel EXE kaldırıcılarını çalıştırır. Yalın adlar yalnızca System32 veya PATH içindeki bir EXE'ye çözümlenir. WinGet ve Chocolatey kendi yerel yürütülebilir dosyalarını gerektirir. Yalnızca CMD veya PowerShell shim'i içeren Scoop kurulumları atlanır. BAT, CMD, PS1 ve MSI dosyaları doğrudan başlatılamaz. MSI kaldırmaları msiexec.exe kullanır. Güvenilir bir özel kanca için bir yorumlayıcı EXE'yi açıkça belirtin ve sihirbazda onaylamadan önce komutu gözden geçirin.

**Komut dosyası geçişi.** `--dry-run` ile bir deneme çalışması yapın, ardından `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge` veya `self-clean` komutlarını yetkilendirmek için `--yes` kullanın. Yükseltilmiş HKLM geri yüklemeleri için `rbu quarantine restore BATCH_ID --machine --yes` kullanın. Onay eksikse komut, istem göstermeden 2 çıkış koduyla sonlanır. Her iki çalıştırmada da aynı modu koruyun. CLI varsayılan olarak `--quiet` kullanır ve sessiz komutu olmayan uygulamaları atlar. Satıcının normal kaldırıcısını çalıştırmak için `--interactive` kullanın. Kanallar ve `--json` yalnızca çıktıyı etkiler. Atlananlar önizleme sırasında bile 3 çıkış koduyla döner. Çalıştırmadan önce `plan` ve temizlik raporunu inceleyin. Windows bileşenleri yükseltme gerektirir; yeniden başlatmada silme de yönetici hakları gerektirir. Satıcıya özgü gereksinimler ve canlı kilitler sonucu yine de değiştirebilir.

</details>

<details>
<summary>Artıkları inceleme ve başlangıç yedeklerini geri yükleme</summary>

Uygulama kaldırıldıktan sonra artık bulucuyu kullanarak uygulama adına göre arama yapın.
Belirli bir dosyayı korumak için onay kutusunun işaretini kaldırın. RBU, tamamen
listeleyemediği klasörleri atlar. Bunları Explorer'da incelemek için **Klasörü aç** seçeneğini kullanın. Komut satırında,
`--remove-junk`, `--include-app-data` eklemediğiniz sürece uygulama verilerini korur.
Güven eşiği ve paylaşılan yol denetimleri yine de geçerlidir.

Kişisel belge ve kayıt dosyası artıkları inceleme için işaretlenir, varsayılan olarak seçilmez ve açıkça seçilmedikçe atlanır. CLI `scan-junk` tablosu bunları `REVIEW` sütununda işaretler ve nedenini `REASON` sütununda açıklar.

Bir başlangıç girdisini kaldırmadan önce RBU bir kopyayı
`%LOCALAPPDATA%\rbu\quarantine` altındaki bir karantina grubuna (yükseltilmiş oturumda
makine genelindeki girdiler için `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine` altına)
kaydeder. Kopyalama başarısız olursa kaldırma durur. Komut bağımsız değişkenleri ve görev
tanımları içerebilecekleri için bu grupları gizli tutun.

- Başlangıç yedeğini GUI'de **Geçmiş** üzerinden veya CLI'de `rbu quarantine list` ile
  grup kimliğini bulup `rbu quarantine restore <BATCH_ID> --yes` çalıştırarak geri yükleyin
  (önce `--dry-run` ile önizleyin).
- Yükseltilmiş oturumda alınan makine genelindeki başlangıç girdileri için yönetici olarak
  `rbu quarantine restore <BATCH_ID> --machine --yes` komutunu çalıştırın
  (önce `--dry-run` ile önizleyin).
- Geri yükleme, mevcut girdilerin üzerine yazmadan Run/RunOnce değerlerini özgün Kayıt Defteri
  görünümüne, zamanlanmış görevleri veya Başlangıç klasörü dosya/kısayollarını geri getirir.

</details>

## Kaynaktan Derleme

Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK ve PowerShell gerektirir. Yükleyici derlemeleri Inno Setup 6.7.1'in taşınabilir bir kopyasını indirir ve çıkarmadan önce sabitlenmiş SHA-256 değerini doğrular.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Derleme ve paketleme için aynı hedefi kullanın. ARM64 için hem hedef üçlüsünde hem de kaynak dizininde `x86_64` yerine `aarch64` kullanın. Sürüm paketlerini `dist\` dizinine derlemek için:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>Kare ölçümleri</summary>

5.000 girişlik iki test sondasını Windows test profilinde bağımsız olarak çalıştırın. Her biri, ısınma sonrasında başsız egui ile 12 karelik bir çalıştırmanın medyanını kaydeder. Her test yürütülebilir dosyasının en yüksek çalışma kümesini ayrı ayrı ölçün. Sonuçlar, GPU sunumu hariç düzen ve şekil hazırlığını içerir.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

Canlı günlük en son 1.024 iletiyi gösterir. Günlüğü kopyala, tüm çalıştırmayı dışa aktarır.

</details>

---

<a id="license"></a>

## Lisans
Tercihinize göre [MIT](../../LICENSE-MIT) veya [Apache-2.0](../../LICENSE-APACHE) lisansları altında çift lisanslıdır.
