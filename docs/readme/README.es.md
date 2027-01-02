<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Desinstala software de Windows en masa, elimina los restos y mantén tu PC limpio.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Una reescritura nativa y rápida en Rust de Bulk Crap Uninstaller para Windows 10 y 11 (x64 &amp; Arm64).</p>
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
    <strong>Español</strong> ·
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

RBU es una reescritura independiente en Rust, desarrollada desde cero, de [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller). Se distribuye como binarios nativos autocontenidos (sin entorno de ejecución .NET, sin WebView2, sin servicio en segundo plano y sin telemetría), con una aplicación de escritorio `egui` de estilo Fluent y una CLI programable que comparten un mismo motor.

> [!NOTE]
> RBU se inspira en BCU, pero no está afiliado ni avalado por Klocman ni por el proyecto BCU.

## Capturas de pantalla

| Oscuro | Claro |
| --- | --- |
| ![Tema oscuro de RBU](../../assets/screenshot-dark.png) | ![Tema claro de RBU](../../assets/screenshot-light.png) |

<details>
<summary>Más pantallas (Administrador de inicio, Restos, Ajustes)</summary>

| Administrador de inicio | Restos del asistente | Ajustes |
| --- | --- | --- |
| ![Administrador de inicio](../../assets/screenshot-startup-dark.png) | ![Restos del asistente](../../assets/screenshot-leftovers-dark.png) | ![Ajustes](../../assets/screenshot-settings-dark.png) |

</details>

### Comparación entre RBU y BCU

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Aspectos destacados

- **GUI en 11 idiomas:** Cambio en vivo sin dependencias entre English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia y Русский, con fuentes de reserva para cada escritura y soporte RTL para árabe.
- **Detección paralela de 14 fuentes:** Registro (HKLM/HKCU de 32 y 64 bits), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, aplicaciones huérfanas y carpetas portátiles personalizadas, además de las Características y Actualizaciones de Windows, ambas opcionales.
- **Interfaz Fluent moderna:** Diseño de cuatro zonas, Administrador de inicio, tabla virtualizada agrupada, mapa de árbol del espacio ocupado en disco, Inspector deslizante, búsqueda clasificada por relevancia y temas Oscuro/Claro/Sistema sin parpadeos.
- **Desinstalación masiva e inteligente:** Ordenación que prioriza lo interactivo, ejecuciones paralelas opcionales de aplicaciones que no son MSI, comprobaciones de salida compatibles con Chromium, ganchos anteriores y posteriores, **Reintentar** / **Finalizar procesos colgados** y opción para forzar la desinstalación de desinstaladores dañados.
- **Eliminación segura de restos y cuarentena:** Eliminación de archivos y del Registro con puntuación de confianza y barreras de revisión, cuarentena verificada con SHA-256, alternativa de la Papelera de reciclaje y copias de seguridad `.reg` autenticadas.
- **Clasificación rápida y herramientas avanzadas:** Comprobaciones de firma, caché de uso de disco, selección entre búsquedas, etiquetas, coincidencia por **Ventana de destino**, preajustes `.rbul`/`.bcul`, menú contextual del Explorador, Historial de desinstalación y actualizaciones verificadas.

## Seguridad ante todo

Consulta las [instrucciones para informar de forma privada](../../SECURITY.md) antes de compartir detalles sensibles. Para correcciones habituales, consulta la [guía de contribución](../../CONTRIBUTING.md).

- **Se inicia sin elevación** por diseño: solo se eleva para eliminar aplicaciones de todos los usuarios, claves de HKLM o crear un punto de restauración. La opción **Ajustes → General → Iniciar siempre como administrador**, que se activa manualmente, solicita UAC al abrir la GUI; si se cancela, continúa sin elevación.
- **Cuarentena:** Restaura con la misma cuenta y el mismo nivel de elevación. Las sesiones normales usan `%LOCALAPPDATA%\rbu\quarantine` para los datos de usuario. Las sesiones elevadas usan `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. Los lotes de usuario antiguos no se pueden restaurar con elevación. La limpieza de varios volúmenes requiere una transferencia confirmada a la Papelera de reciclaje. Los datos de recuperación de máquina en `%ProgramData%\RBU-Recovery-v1\<SID>` nunca se eliminan con `/PURGEDATA` ni con `rbu self-clean --all`; elimine explícitamente un lote de máquina seleccionado con `rbu quarantine purge BATCH_ID --machine --yes` en una sesión elevada.
- **Copias de seguridad del Registro:** Restaura HKCU sin elevación. Para HKLM, revisa el lote como administrador y confírmalo con `rbu quarantine restore BATCH_ID --machine --yes`. La restauración conserva la vista del Registro y omite los valores idénticos. Los valores en conflicto revierten el archivo afectado.
- **Barreras estrictas:** Lista de exclusión de rutas del sistema, protección de restos compartidos, resguardos para nombres genéricos y bloqueos estrictos que impiden la acción Forzar desinstalación en entradas Protegidas, del sistema, Store/AppX, de lanzadores de juegos, MSI y de raíces del sistema.
- **Seguridad de memoria:** `rbu-core`, `rbu-cli` y `rbu-gui` aplican `#![forbid(unsafe_code)]`; toda la FFI de Win32/WinRT está aislada en `rbu-win32`.
<a id="installation"></a>

## Instalación

Descarga la versión más reciente desde [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| Plataforma | Instalador | ZIP portátil |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Instalador:** Admite instalaciones por usuario (sin administrador) o para todos los usuarios, accesos directos opcionales y la adición de `rbu` a `PATH`.
- **Portátil:** Extrae y ejecuta `rbu-gui.exe` o `rbu.exe`.
- **Actualizaciones:** La instalación automática comprueba el SHA-256 e intenta la atestación de compilación de GitHub para el flujo de trabajo y la etiqueta de versión exactos, con GitHub CLI, en el directorio estándar Program Files. Sin `RBU_REQUIRE_ATTESTATION=1`, si falta la CLI o no está autenticada, se omite la atestación con una advertencia. Si falla la verificación de la atestación, o si falta la CLI o no está autenticada con `RBU_REQUIRE_ATTESTATION=1`, se rechaza la actualización.

> [!WARNING]
> La firma Authenticode es opcional. Windows SmartScreen puede advertir sobre compilaciones sin firmar. Una suma de comprobación detecta cambios en el archivo. Verifica la procedencia con la atestación que se muestra a continuación.

<details>
<summary>Lista de verificación de publicación y firma para mantenedores</summary>

**Mantenedores.** Espera a que la ejecución de CI de la rama principal, incluidas las pruebas de la versión, termine correctamente en el commit candidato exacto antes de crear una etiqueta de versión nueva. Protege las etiquetas de versión contra ediciones y eliminación en las reglas del repositorio. Una versión fallida necesita una etiqueta nueva si su commit cambia. Para firmar versiones, configura `RBU_SIGNING_PFX` (PFX en base64) y `RBU_SIGNING_PASSWORD` como secretos de Actions. Establece la variable del repositorio `RBU_REQUIRE_SIGNATURE=true` para bloquear las versiones sin firmar. La firma solo se ejecuta para etiquetas. El publicador comprueba de nuevo la etiqueta y compara el resumen de cada recurso del borrador antes de la publicación.

</details>

### Verificar la procedencia de la versión

Compara el SHA-256 de la descarga con la entrada del nombre de archivo exacto en `SHA256SUMS.txt`. Una coincidencia comprueba la copia local. Para comprobar el origen de la compilación, verifica la atestación con el repositorio, el flujo de trabajo y la etiqueta de versión esperados. Sustituye la versión y el nombre de archivo que descargaste.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

Si la verificación falla, detente antes de instalar. El actualizador automático solo acepta el canal de versiones de este proyecto. Las comprobaciones de Authenticode en los desinstaladores instalados son independientes de la procedencia de la versión.

### Desinstalación y eliminación

- **Instalación con Inno Setup:** Desinstala RBU desde Configuración de Windows o ejecuta el desinstalador con `/VERYSILENT /PURGEDATA` para una desinstalación silenciosa que también elimina la configuración guardada, el Historial de desinstalación, los archivos de registro, los archivos en cuarentena y las copias de seguridad `.reg`. Esto se aplica solo al perfil del usuario actual; los datos de recuperación de máquina en `%ProgramData%\RBU-Recovery-v1` no se eliminan: borre los lotes seleccionados con `rbu quarantine purge BATCH_ID --machine --yes` desde una sesión elevada.
- Cuando hay otra instalación de RBU registrada o que posee un comando del Explorador o un marcador de PATH, la eliminación conserva los datos de usuario compartidos. Solo el actualizador recupera las sesiones de actualización abandonadas.
- **Portátil / Scoop:** `rbu self-clean --dry-run` muestra una vista previa de las eliminaciones. Ejecuta `rbu self-clean --cache-only --yes` para borrar las cachés de ejecución de RBU (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) y los archivos `.tmp` de escritura atómica (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`), o `rbu self-clean --all --yes` para eliminar también todos los datos de usuario guardados de RBU. `rbu self-clean --all` elimina solo los datos de RBU del usuario actual; los lotes de recuperación de máquina en `%ProgramData%\RBU-Recovery-v1` no se eliminan: purgue los lotes seleccionados explícitamente con `rbu quarantine purge BATCH_ID --machine --yes` en una sesión elevada.

## Inicio rápido

### GUI

Ejecuta `rbu-gui.exe`. Usa la barra lateral para buscar, filtrar, agrupar o etiquetar aplicaciones, selecciona todo lo que quieras eliminar entre búsquedas y haz clic en **Desinstalar** (o **Desinstalar silenciosamente** / **Desinstalación forzada**).

Abre directamente un archivo, una carpeta o un acceso directo con `rbu-gui.exe --target-path <path>`, o arrástralo sobre `rbu-gui.exe`. Activa el menú **Desinstalar con RBU en el Explorador** para tu usuario en **Ajustes → Integración del explorador**.

| Atajo | Acción |
| --- | --- |
| `Ctrl+F` | Enfocar la búsqueda |
| `F5` | Volver a escanear aplicaciones |
| `Ctrl+A` | Seleccionar todas las aplicaciones visibles |
| `Up` / `Down` / `Space` | Navegar por las filas / alternar la casilla (o capturar la **Ventana de destino** preparada) |
| `Delete` | Abrir el asistente de desinstalación para la selección |
| `Esc` | Cancelar la **Ventana de destino** o cerrar la ventana modal activa |

### CLI

Las listas `.bcul` simples aceptan como máximo 4,096 entradas. Las importaciones demasiado grandes fallan en su totalidad. Indica un ID instalado exacto cuando un nombre sea ambiguo. La GUI excluye las aplicaciones protegidas de las selecciones de preajustes.

Ejecuta `rbu --help` o `rbu <command> --help` para ver todas las opciones.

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

En las actualizaciones portátiles, el JSON informa `handed_off: true` cuando se inicia el auxiliar. La CLI deja `applied` en false hasta que se pueda confirmar la instalación. En un `rbu update --check --json` posterior, `last_portable_result` muestra el último resultado registrado para esa instalación, si está disponible.

**Códigos de salida:** `0` éxito · `1` fallo/abortado · `2` error de uso · `3` éxito parcial · `4` reinicio requerido.

<details>
<summary>Contrato técnico de la CLI (comprobaciones de firma, comandos de Windows, migración de scripts)</summary>

**Comprobaciones de firma.** Las comprobaciones en segundo plano de la GUI y `--verify-signatures` usan la verificación Authenticode sin conexión, incluidos los catálogos de Windows. El estado JSON `valid` excluye las comprobaciones de revocación; el valor heredado `valid_offline` se lee como `valid`. Añade `--verify-revocation` para solicitar comprobaciones de revocación de la cadena de Windows, que pueden ponerse en contacto con entidades de certificación. Las comprobaciones correctas informan `valid_with_revocation`. `unsigned` significa que no se encontró ninguna firma, mientras que `unchecked` significa que no se obtuvo ningún veredicto. Vuelve a escanear si un ejecutable inspeccionado cambia antes de iniciarse.

**Comandos de Windows.** RBU ejecuta desinstaladores EXE nativos. Los nombres sin ruta solo se resuelven a un EXE en System32 o PATH. WinGet y Chocolatey requieren sus ejecutables nativos. Las instalaciones de Scoop que solo tienen un envoltorio CMD o PowerShell se omiten. Los archivos BAT, CMD, PS1 y MSI no se pueden iniciar directamente. Las eliminaciones de MSI usan msiexec.exe. Para un gancho personalizado de confianza, nombra explícitamente un EXE de intérprete y revisa el comando antes de aprobarlo en el asistente.

**Migración de scripts.** Haz una vista previa con `--dry-run`; después, cambia esa opción por `--yes` para autorizar `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge` o `self-clean`. Para restauraciones de HKLM con elevación, usa `rbu quarantine restore BATCH_ID --machine --yes`. Si falta la confirmación, se sale con el código 2 sin mostrar ningún aviso. Mantén el mismo modo en ambas ejecuciones. La CLI usa `--quiet` de forma predeterminada y omite las aplicaciones que no tienen un comando silencioso. Usa `--interactive` para ejecutar el desinstalador normal del proveedor. Las canalizaciones y `--json` solo afectan a la salida. Las omisiones devuelven el código 3 incluso durante la vista previa. Revisa el `plan` y el informe de eliminación antes de ejecutarlo. Los componentes de Windows necesitan elevación y la eliminación al reiniciar también necesita derechos de administrador. Los requisitos específicos de cada proveedor y los bloqueos activos aún pueden cambiar el resultado.

</details>

<details>
<summary>Revisión de restos y restauración de copias de seguridad de inicio</summary>

Usa el buscador de restos para buscar por nombre de aplicación cuando la aplicación ya no esté.
Desmarca una casilla para conservar un archivo específico. RBU omite las carpetas que no puede
enumerar por completo. Usa **Abrir carpeta** para inspeccionarlas en el Explorador. En la línea de comandos,
`--remove-junk` conserva los datos de la aplicación a menos que añadas `--include-app-data`.
El umbral de confianza y las comprobaciones de rutas compartidas siguen aplicándose.

Los restos de documentos personales y archivos de guardado se marcan para revisión, no se seleccionan de forma predeterminada y se omiten a menos que se seleccionen explícitamente. La tabla de `scan-junk` de la CLI los marca en la columna `REVIEW` y explica el motivo en `REASON`.

Antes de eliminar una entrada de inicio, RBU guarda una copia en un lote de cuarentena
en `%LOCALAPPDATA%\rbu\quarantine` (o `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
para entradas de toda la máquina en una sesión elevada). La eliminación se detiene si la copia
falla. Mantén estos lotes en privado: pueden contener argumentos de comandos y definiciones de tareas.

- Restaura una copia de seguridad de inicio desde **Historial** en la GUI, o desde la CLI
  buscando su ID de lote con `rbu quarantine list` y ejecutando
  `rbu quarantine restore <BATCH_ID> --yes` (previsualiza primero con `--dry-run`).
- Para entradas de inicio de toda la máquina capturadas en una sesión elevada, ejecuta
  `rbu quarantine restore <BATCH_ID> --machine --yes` como administrador
  (previsualiza primero con `--dry-run`).
- La restauración recrea los valores Run/RunOnce en su vista original del Registro,
  las tareas programadas o los archivos/accesos directos de la carpeta de Inicio sin
  sobrescribir entradas existentes.

</details>

## Compilación desde el código fuente

Requiere Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK y PowerShell. Las compilaciones del instalador descargan una copia portátil de Inno Setup 6.7.1 y verifican el SHA-256 fijado antes de extraerla.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Usa el mismo destino para la compilación y el empaquetado. Para ARM64, sustituye `x86_64` por `aarch64` tanto en el triple de destino como en el directorio de origen. Para compilar los paquetes de versión en `dist\`:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>Mediciones de fotogramas</summary>

Ejecuta las dos pruebas de 5,000 entradas de forma independiente en el perfil de prueba de Windows. Cada una registra la mediana de 12 fotogramas de egui sin interfaz después del calentamiento. Mide por separado el pico del conjunto de trabajo de cada ejecutable de prueba. Los resultados incluyen la preparación del diseño y de las formas, y excluyen la presentación de la GPU.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

El registro en vivo muestra los últimos 1,024 mensajes. Copiar registro exporta toda la ejecución.

</details>

---
<a id="license"></a>

## Licencia

Licencia dual bajo [MIT](../../LICENSE-MIT) o [Apache-2.0](../../LICENSE-APACHE), a tu elección.
