<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Hapus instalan perangkat lunak Windows secara massal, bersihkan sisa, dan jaga PC Anda tetap bersih.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Penulisan ulang Rust native yang cepat dari Bulk Crap Uninstaller untuk Windows 10 dan 11 (x64 &amp; Arm64).</p>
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
    <strong>Bahasa Indonesia</strong> ·
    <a href="README.ru.md">Русский</a>
  </p>
  <!-- Pending listings: uncomment each line once the package is live.
    <img src="https://img.shields.io/badge/Scoop-RBU-2f81f7?style=for-the-badge" alt="Scoop">
    <img src="https://img.shields.io/badge/WinGet-RBU-0078D4?style=for-the-badge" alt="WinGet">
  -->
</div>

---

RBU adalah penulisan ulang Rust clean-room yang independen dari [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller). RBU dirilis sebagai biner native mandiri (tanpa runtime .NET, tanpa WebView2, tanpa layanan latar belakang, tanpa telemetri) dengan aplikasi desktop `egui` bergaya Fluent sekaligus CLI yang dapat diskrip; keduanya berbagi satu mesin.

> [!NOTE]
> RBU terinspirasi oleh BCU tetapi tidak berafiliasi dengan maupun didukung oleh Klocman atau proyek BCU.

## Tangkapan Layar

| Gelap | Terang |
| --- | --- |
| ![Tema Gelap RBU](../../assets/screenshot-dark.png) | ![Tema Terang RBU](../../assets/screenshot-light.png) |

<details>
<summary>Layar lainnya (Manajer Startup, Sisa, Pengaturan)</summary>

| Manajer Startup | Sisa Wizard | Pengaturan |
| --- | --- | --- |
| ![Manajer Startup](../../assets/screenshot-startup-dark.png) | ![Sisa Wizard](../../assets/screenshot-leftovers-dark.png) | ![Pengaturan](../../assets/screenshot-settings-dark.png) |

</details>

### Perbandingan RBU vs BCU

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Sorotan

- **GUI 11 Bahasa:** Peralihan langsung tanpa dependensi untuk English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia, dan Русский, dengan cadangan font skrip dan dukungan RTL Arab.
- **Penemuan Paralel 14 Sumber:** Registri (HKLM/HKCU 32- dan 64-bit), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, aplikasi yatim piatu, dan folder portabel khusus — ditambah Fitur dan Pembaruan Windows yang diaktifkan secara opsional.
- **UI Fluent Modern:** Tata letak empat zona, Manajer Startup, tabel virtual terkelompok, peta hierarki penggunaan disk, Inspektur geser, pencarian berperingkat, dan tema Gelap/Terang/Sistem tanpa kedipan.
- **Hapus Instalan Massal & Hapus instalan paksa yang Cerdas:** Urutan yang mengutamakan interaktif, eksekusi non-MSI paralel yang diaktifkan secara opsional, pemeriksaan keluar yang sadar Chromium, hook sebelum/sesudah, **Coba Lagi** / **Hentikan yang Macet**, dan **Hapus instalan paksa** untuk penghapus instalan yang rusak.
- **Pembersihan Sisa & Karantina yang Aman:** Pembersihan file dan registri dengan skor keyakinan serta rambu pengaman peninjauan, karantina terverifikasi SHA-256, fallback Tempat Sampah, dan cadangan `.reg` terautentikasi.
- **Triase Cepat & Alat Tingkat Lanjut:** Pemeriksaan tanda tangan, cache penggunaan disk, pemilihan lintas pencarian, tag, pencocokan **Jendela Sasaran**, preset `.rbul`/`.bcul`, menu konteks Penjelajah, riwayat, dan pembaruan terverifikasi.

## Keselamatan Diutamakan

Baca [panduan pelaporan privat](../../SECURITY.md) sebelum membagikan detail sensitif. Untuk perbaikan biasa, lihat [panduan kontribusi](../../CONTRIBUTING.md).

- **Dimulai tanpa elevasi** secara desain—tingkatkan hak hanya saat menghapus aplikasi semua pengguna, kunci HKLM, atau membuat titik pemulihan. Opsi **Pengaturan → Umum → Selalu luncurkan sebagai administrator** yang diaktifkan secara opsional meminta UAC saat GUI dibuka; membatalkannya akan tetap melanjutkan tanpa elevasi.
- **Karantina:** Pulihkan dengan akun dan tingkat peningkatan hak yang sama. Sesi biasa menggunakan `%LOCALAPPDATA%\rbu\quarantine` untuk data pengguna. Sesi yang ditingkatkan menggunakan `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. Batch pengguna lama tidak dapat dipulihkan dengan peningkatan hak. Pembersihan lintas volume memerlukan pemindahan terkonfirmasi ke Tempat Sampah. Data pemulihan mesin di `%ProgramData%\RBU-Recovery-v1\<SID>` tidak pernah dihapus oleh `/PURGEDATA` atau `rbu self-clean --all`; hapus batch mesin tertentu secara eksplisit dengan `rbu quarantine purge BATCH_ID --machine --yes` dalam sesi yang ditingkatkan.
- **Cadangan registri:** Pulihkan HKCU tanpa peningkatan hak. Untuk HKLM, pratinjau batch sebagai administrator dan konfirmasi dengan `rbu quarantine restore BATCH_ID --machine --yes`. Pemulihan mempertahankan tampilan registri dan melewati nilai yang identik. Nilai yang bertentangan akan mengembalikan file terpengaruh ke keadaan sebelumnya.
- **Pagar pengaman yang ketat:** Daftar tolak jalur sistem, perlindungan sisa bersama, penjaga nama generik, dan pemblokiran ketat Hapus instalan paksa untuk entri Dilindungi, Komponen sistem, Store/AppX, peluncur game, MSI, dan akar sistem.
- **Keamanan memori:** `rbu-core`, `rbu-cli`, dan `rbu-gui` menegakkan `#![forbid(unsafe_code)]`; semua FFI Win32/WinRT diisolasi di `rbu-win32`.
<a id="installation"></a>

## Instalasi

Unduh rilis terbaru dari [Rilis GitHub](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| Platform | Pemasang | ZIP Portabel |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Pemasang:** Mendukung instalasi per pengguna (tanpa admin) atau semua pengguna, pintasan opsional, dan menambahkan `rbu` ke `PATH`.
- **Portabel:** Ekstrak dan jalankan `rbu-gui.exe` atau `rbu.exe`.
- **Pembaruan:** Instalasi otomatis memeriksa SHA-256 dan mencoba atestasi build GitHub untuk alur kerja rilis dan tag yang persis cocok menggunakan GitHub CLI di direktori Program Files standar. Tanpa `RBU_REQUIRE_ATTESTATION=1`, CLI yang tidak ada atau tidak terautentikasi akan melewati atestasi dengan peringatan. Verifikasi atestasi yang gagal, atau CLI yang tidak ada atau tidak terautentikasi saat `RBU_REQUIRE_ATTESTATION=1`, akan menolak pembaruan.

> [!WARNING]
> Penandatanganan Authenticode bersifat opsional. Windows SmartScreen dapat memperingatkan tentang build yang tidak ditandatangani. Checksum mendeteksi perubahan file. Verifikasi asal-usul dengan atestasi di bawah ini.

<details>
<summary>Daftar periksa rilis &amp; penandatanganan pengelola</summary>

**Pengelola.** Tunggu hingga eksekusi CI cabang utama, termasuk pengujian rilis, lulus pada komit kandidat yang persis sebelum membuat tag versi baru. Lindungi tag rilis dari pengeditan dan penghapusan dalam aturan repositori. Rilis yang gagal memerlukan tag baru jika komitnya berubah. Untuk menandatangani rilis, konfigurasikan `RBU_SIGNING_PFX` (PFX base64) dan `RBU_SIGNING_PASSWORD` sebagai rahasia Actions. Setel variabel repositori `RBU_REQUIRE_SIGNATURE=true` untuk memblokir rilis yang tidak ditandatangani. Penandatanganan hanya berjalan untuk tag. Penerbit memeriksa tag sekali lagi dan membandingkan setiap digest aset draf sebelum publikasi.

</details>

### Verifikasi asal-usul rilis

Bandingkan SHA-256 unduhan dengan entri untuk nama file persis tersebut di `SHA256SUMS.txt`. Kecocokan memeriksa salinan lokal. Untuk memeriksa asal-usul build, verifikasi atestasi terhadap repositori, alur kerja, dan tag versi yang diharapkan. Ganti versi dan nama file yang Anda unduh.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

Jika verifikasi gagal, hentikan sebelum instalasi. Pembaruan otomatis hanya menerima saluran rilis proyek ini. Pemeriksaan Authenticode pada penghapus instalan yang terpasang terpisah dari asal-usul rilis.

### Hapus instalan & pembersihan

- **Instalasi Inno Setup:** Hapus instalan RBU dari Pengaturan Windows, atau jalankan penghapus instalan dengan `/VERYSILENT /PURGEDATA` untuk hapus instalan senyap yang juga menghapus pengaturan tersimpan, riwayat, log, file yang dikarantina, dan cadangan `.reg`. Ini hanya berlaku untuk profil pengguna saat ini; data pemulihan mesin di `%ProgramData%\RBU-Recovery-v1` tidak dihapus—hapus batch tertentu dengan `rbu quarantine purge BATCH_ID --machine --yes` dari sesi yang ditingkatkan.
- Saat instalasi RBU lain terdaftar atau memiliki perintah Penjelajah atau penanda PATH, pembersihan mempertahankan data pengguna bersama. Hanya pemutakhir yang mengambil kembali sesi pembaruan yang terbengkalai.
- **Portabel / Scoop:** `rbu self-clean --dry-run` menampilkan pratinjau penghapusan. Jalankan `rbu self-clean --cache-only --yes` untuk membersihkan cache runtime RBU (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) dan file `.tmp` penulisan atomik (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`), atau `rbu self-clean --all --yes` untuk menghapus semua data pengguna RBU yang tersimpan sekaligus. `rbu self-clean --all` hanya menghapus data RBU pengguna saat ini; batch pemulihan mesin di `%ProgramData%\RBU-Recovery-v1` tidak dihapus—hapus batch tertentu secara eksplisit dengan `rbu quarantine purge BATCH_ID --machine --yes` dalam sesi yang ditingkatkan.

## Mulai Cepat

### GUI

Jalankan `rbu-gui.exe`. Gunakan bilah sisi untuk mencari, memfilter, mengelompokkan, atau memberi tag pada aplikasi, pilih semua yang ingin Anda hapus instalan di seluruh pencarian, lalu klik **Hapus instalan** (atau **Hapus instalan secara senyap** / **Hapus instalan paksa**).

Buka file, folder, atau pintasan secara langsung dengan `rbu-gui.exe --target-path <path>`, atau jatuhkan ke `rbu-gui.exe`. Aktifkan menu **Hapus instalan dengan RBU di Penjelajah** per pengguna di **Pengaturan → Integrasi penjelajah**.

| Pintasan | Tindakan |
| --- | --- |
| `Ctrl+F` | Fokus ke pencarian |
| `F5` | Pindai ulang aplikasi |
| `Ctrl+A` | Pilih semua aplikasi yang terlihat |
| `Up` / `Down` / `Space` | Navigasi baris / alihkan kotak centang (atau tangkap **Jendela Sasaran** yang siap) |
| `Delete` | Buka wizard hapus instalan untuk pilihan |
| `Esc` | Batalkan **Jendela Sasaran** atau tutup modal aktif |

### CLI

Daftar `.bcul` biasa menerima paling banyak 4,096 entri. Impor yang melebihi batas gagal seluruhnya. Berikan ID terpasang yang tepat bila nama ambigu. GUI mengecualikan aplikasi yang dilindungi dari pilihan preset.

Jalankan `rbu --help` atau `rbu <command> --help` untuk opsi lengkap.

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

Untuk pembaruan portabel, JSON melaporkan `handed_off: true` saat program pembantu dimulai. CLI membiarkan `applied` bernilai false hingga instalasi dapat dikonfirmasi. Pada `rbu update --check --json` berikutnya, `last_portable_result` menunjukkan hasil terakhir yang tercatat untuk instalasi tersebut, jika tersedia.

**Kode keluar:** `0` berhasil · `1` gagal/dibatalkan · `2` kesalahan penggunaan · `3` berhasil sebagian · `4` reboot diperlukan.

<details>
<summary>Kontrak teknis CLI (pemeriksaan tanda tangan, perintah Windows, migrasi skrip)</summary>

**Pemeriksaan tanda tangan.** Pemeriksaan latar belakang GUI dan `--verify-signatures` menggunakan verifikasi Authenticode offline, termasuk katalog Windows. Status JSON `valid` tidak termasuk pemeriksaan pencabutan; nilai lama `valid_offline` dibaca sebagai `valid`. Tambahkan `--verify-revocation` untuk meminta pemeriksaan pencabutan rantai Windows, yang dapat menghubungi otoritas sertifikat. Pemeriksaan yang berhasil melaporkan `valid_with_revocation`. `unsigned` berarti tidak ada tanda tangan yang ditemukan, sedangkan `unchecked` berarti tidak ada putusan yang diperoleh. Pindai ulang jika executable yang diperiksa berubah sebelum diluncurkan.

**Perintah Windows.** RBU menjalankan penghapus instalan EXE native. Nama tanpa jalur hanya diselesaikan ke EXE di System32 atau PATH. WinGet dan Chocolatey memerlukan executable native masing-masing. Instalasi Scoop yang hanya memiliki shim CMD atau PowerShell dilewati. File BAT, CMD, PS1, dan MSI tidak dapat diluncurkan langsung. Penghapusan MSI menggunakan msiexec.exe. Untuk hook kustom yang tepercaya, sebutkan EXE interpreter secara eksplisit dan tinjau perintahnya sebelum menyetujuinya di wizard.

**Migrasi skrip.** Pratinjau dengan `--dry-run`, lalu ganti dengan `--yes` untuk mengotorisasi `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge`, atau `self-clean`. Untuk pemulihan HKLM yang ditingkatkan, gunakan `rbu quarantine restore BATCH_ID --machine --yes`. Tanpa konfirmasi, proses keluar dengan kode 2 tanpa prompt. Pertahankan mode yang sama untuk kedua eksekusi. CLI secara default memakai `--quiet` dan melewati aplikasi tanpa perintah senyap. Gunakan `--interactive` untuk menjalankan penghapus instalan normal vendor. Pipa dan `--json` hanya memengaruhi keluaran. Aplikasi yang dilewati mengembalikan kode 3 bahkan selama pratinjau. Tinjau `plan` dan laporan pembersihan sebelum menjalankan. Komponen Windows memerlukan peningkatan hak dan pembersihan saat reboot juga memerlukan hak administrator. Persyaratan khusus vendor dan kunci aktif masih dapat mengubah hasil.

</details>

<details>
<summary>Meninjau sisa &amp; memulihkan cadangan Startup</summary>

Gunakan pencari sisa untuk mencari berdasarkan nama aplikasi setelah aplikasi tersebut hilang.
Hapus centang pada kotak untuk mempertahankan file tertentu. RBU melewati folder yang tidak dapat
mencantumkan isinya sepenuhnya. Gunakan **Buka folder** untuk memeriksanya di Penjelajah. Di baris perintah,
`--remove-junk` mempertahankan data aplikasi kecuali Anda menambahkan `--include-app-data`.
Ambang keyakinan dan pemeriksaan jalur bersama tetap berlaku.

Sisa dokumen pribadi dan file simpanan ditandai untuk ditinjau, tidak dipilih secara default, dan dilewati kecuali dipilih secara eksplisit. Tabel `scan-junk` CLI menandainya di kolom `REVIEW` dan menjelaskan alasannya di `REASON`.

Sebelum menghapus entri Startup, RBU menyimpan salinannya dalam batch karantina
di bawah `%LOCALAPPDATA%\rbu\quarantine` (atau `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
untuk entri seluruh mesin dalam sesi yang ditingkatkan). Penghapusan berhenti jika
penyimpanan gagal. Jaga kerahasiaan batch ini karena dapat berisi argumen perintah dan
definisi tugas.

- Pulihkan cadangan startup dari **Riwayat** di GUI, atau dari CLI dengan mencari ID batch
  menggunakan `rbu quarantine list` lalu menjalankan `rbu quarantine restore <BATCH_ID> --yes`
  (lihat pratinjau dulu dengan `--dry-run`).
- Untuk entri startup seluruh mesin yang dicadangkan dalam sesi yang ditingkatkan, jalankan
  `rbu quarantine restore <BATCH_ID> --machine --yes` sebagai administrator
  (lihat pratinjau dulu dengan `--dry-run`).
- Pemulihan mengembalikan nilai Run/RunOnce ke tampilan registri aslinya, tugas terjadwal,
  atau file/pintasan folder Startup tanpa menimpa entri yang sudah ada.

</details>

## Membangun dari Sumber

Memerlukan Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK, dan PowerShell. Build pemasang mengunduh salinan portabel Inno Setup 6.7.1 dan memverifikasi SHA-256 yang dipatok sebelum ekstraksi.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Gunakan target yang sama untuk kompilasi dan pengemasan. Untuk ARM64, ganti `x86_64` dengan `aarch64` baik di triple target maupun direktori sumber. Untuk membangun paket rilis ke `dist\`:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>Pengukuran frame</summary>

Jalankan dua probe 5,000 entri secara terpisah di profil uji Windows. Masing-masing mencatat median dari 12 frame egui headless setelah pemanasan. Ukur working set puncak dari setiap executable uji secara terpisah. Hasil mencakup persiapan tata letak dan bentuk, tidak termasuk penyajian GPU.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

Log langsung menampilkan 1,024 pesan terbaru. Salin log mengekspor seluruh eksekusi.

</details>

---
<a id="license"></a>

## Lisensi

Dilisensikan secara ganda di bawah [MIT](../../LICENSE-MIT) atau [Apache-2.0](../../LICENSE-APACHE), sesuai pilihan Anda.
