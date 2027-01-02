<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Désinstallez des logiciels Windows en masse, nettoyez les résidus et gardez votre PC propre.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Réécriture rapide et native en Rust de Bulk Crap Uninstaller pour Windows 10 et 11 (x64 &amp; Arm64).</p>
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
    <strong>Français</strong> ·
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

RBU est une réécriture indépendante en Rust de [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller), conçue sans reprendre son code source. Elle est distribuée sous forme de binaires natifs autonomes (aucun runtime .NET, aucune WebView2, aucun service en arrière-plan, aucune télémétrie), avec une application de bureau `egui` au style Fluent et une CLI scriptable partageant un même moteur.

> [!NOTE]
> RBU s'inspire de BCU, mais n'est ni affilié ni approuvé par Klocman ou le projet BCU.

## Captures d'écran

| Sombre | Clair |
| --- | --- |
| ![Thème sombre de RBU](../../assets/screenshot-dark.png) | ![Thème clair de RBU](../../assets/screenshot-light.png) |

<details>
<summary>Autres écrans (Gestionnaire de démarrage, Résidus, Paramètres)</summary>

| Gestionnaire de démarrage | Résidus de l'assistant | Paramètres |
| --- | --- | --- |
| ![Gestionnaire de démarrage](../../assets/screenshot-startup-dark.png) | ![Résidus de l'assistant](../../assets/screenshot-leftovers-dark.png) | ![Paramètres](../../assets/screenshot-settings-dark.png) |

</details>

### Comparaison entre RBU et BCU

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Points forts

- **Interface en 11 langues :** changement de langue instantané sans dépendance pour English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia et Русский, avec polices de secours par écriture et prise en charge de l'arabe de droite à gauche.
- **Découverte parallèle depuis 14 sources :** Registre (HKLM/HKCU 32 et 64 bits), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, applications orphelines et dossiers portables personnalisés — ainsi que les fonctionnalités et mises à jour Windows en option.
- **Interface Fluent moderne :** disposition en quatre zones, Gestionnaire de démarrage, tableau virtualisé groupé, arborescence de l'espace disque, Inspecteur en panneau coulissant, recherche classée et thèmes Sombre/Clair/Système sans scintillement.
- **Désinstallation groupée et forcée intelligente :** classement priorisant le mode interactif, exécutions parallèles non-MSI en option, contrôles de sortie adaptés à Chromium, hooks avant/après, **Réessayer** / **Arrêter le processus bloqué** et **Désinstallation forcée** pour les désinstalleurs défaillants.
- **Nettoyage sécurisé des résidus et de la quarantaine :** nettoyage des fichiers et du registre avec score de confiance et garde-fous de révision, quarantaine vérifiée par SHA-256, repli vers la Corbeille et sauvegardes `.reg` authentifiées.
- **Triage rapide et outils avancés :** vérifications de signature, cache d'utilisation du disque, sélection inter-recherches, balises, correspondance de la **Fenêtre cible**, préréglages `.rbul`/`.bcul`, menu contextuel de l'Explorateur, Historique des désinstallations et mises à jour vérifiées.

## La sécurité avant tout

Lisez les [instructions de signalement privé](../../SECURITY.md) avant de partager des informations sensibles. Pour les correctifs ordinaires, consultez le [guide de contribution](../../CONTRIBUTING.md).

- **Démarre sans élévation** par conception — élevez les privilèges uniquement pour supprimer des applications installées pour tous les utilisateurs, les clés HKLM ou créer des points de restauration. L'option **Paramètres → Général → Toujours lancer en tant qu'administrateur** demande l'UAC à l'ouverture de l'interface graphique ; l'annulation continue sans élévation.
- **Quarantaine :** restaurez avec le même compte et le même niveau d'élévation. Les sessions ordinaires utilisent `%LOCALAPPDATA%\rbu\quarantine` pour les données utilisateur. Les sessions élevées utilisent `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. Les anciens lots utilisateur ne peuvent pas être restaurés avec élévation. Le nettoyage inter-volumes exige un transfert confirmé vers la Corbeille. Les données de récupération machine sous `%ProgramData%\RBU-Recovery-v1\<SID>` ne sont jamais supprimées par `/PURGEDATA` ni par `rbu self-clean --all` ; supprimez explicitement un lot machine sélectionné avec `rbu quarantine purge BATCH_ID --machine --yes` dans une session élevée.
- **Sauvegardes du registre :** restaurez HKCU sans élévation. Pour HKLM, prévisualisez le lot en tant qu'administrateur et confirmez avec `rbu quarantine restore BATCH_ID --machine --yes`. La restauration préserve la vue du registre et ignore les valeurs identiques. En cas de valeurs conflictuelles, le fichier concerné est restauré dans son état précédent.
- **Garde-fous stricts :** liste de blocage des chemins système, protection des résidus partagés, garde-fous pour les noms génériques et blocages stricts de la Désinstallation forcée pour les entrées Protégées, système, Store/AppX, de lanceurs de jeux, MSI et de racine du système.
- **Sécurité mémoire :** `rbu-core`, `rbu-cli` et `rbu-gui` imposent `#![forbid(unsafe_code)]` ; toute la FFI Win32/WinRT est isolée dans `rbu-win32`.
<a id="installation"></a>

## Installation

Téléchargez la dernière version depuis [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest) :

| Plateforme | Programme d'installation | ZIP portable |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Programme d'installation :** prend en charge les installations par utilisateur (sans administrateur) ou pour tous les utilisateurs, les raccourcis en option et l'ajout de `rbu` à `PATH`.
- **Portable :** décompressez l'archive et exécutez `rbu-gui.exe` ou `rbu.exe`.
- **Mises à jour :** l'installation automatique vérifie le SHA-256 et tente de valider l'attestation de compilation GitHub pour le flux de travail et l'étiquette de version exacts, à l'aide de la GitHub CLI, dans le répertoire Program Files standard. Sans `RBU_REQUIRE_ATTESTATION=1`, si la CLI est absente ou non authentifiée, l'attestation est ignorée avec un avertissement. Un échec de la vérification de l'attestation, ou une CLI absente ou non authentifiée lorsque `RBU_REQUIRE_ATTESTATION=1` est défini, entraîne le refus de la mise à jour.

> [!WARNING]
> La signature Authenticode est facultative. Windows SmartScreen peut afficher un avertissement pour les versions non signées. Une somme de contrôle détecte les modifications de fichiers. Vérifiez la provenance à l'aide de l'attestation ci-dessous.

<details>
<summary>Liste de contrôle des mainteneurs pour la publication et la signature</summary>

**Mainteneurs.** Attendez que l'exécution CI de la branche main, y compris les tests de publication, réussisse sur le commit candidat exact avant de créer une nouvelle étiquette de version. Protégez les étiquettes de publication contre les modifications et la suppression dans les règles du dépôt. Une publication échouée nécessite une nouvelle étiquette si son commit change. Pour signer les publications, configurez `RBU_SIGNING_PFX` (PFX en base64) et `RBU_SIGNING_PASSWORD` comme secrets GitHub Actions. Définissez la variable de dépôt `RBU_REQUIRE_SIGNATURE=true` pour bloquer les publications non signées. La signature ne s'exécute que pour les étiquettes. Le processus de publication vérifie à nouveau l'étiquette et compare l'empreinte de chaque ressource du brouillon avant la publication.

</details>

### Vérifier la provenance de la publication

Comparez le SHA-256 du téléchargement avec l'entrée correspondant à ce nom de fichier exact dans `SHA256SUMS.txt`. Une correspondance vérifie la copie locale. Pour vérifier l'origine de la compilation, validez l'attestation par rapport au dépôt, au flux de travail et à l'étiquette de version attendus. Remplacez la version et le nom de fichier par ceux que vous avez téléchargés.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

Si la vérification échoue, arrêtez-vous avant l'installation. Le programme de mise à jour automatique n'accepte que le canal de publication de ce projet. Les contrôles Authenticode sur les désinstalleurs des applications installées sont distincts de la provenance de la publication.

## Désinstallation et nettoyage

- **Installation Inno Setup :** désinstallez RBU depuis les Paramètres Windows, ou exécutez le désinstalleur avec `/VERYSILENT /PURGEDATA` pour une désinstallation silencieuse qui supprime aussi les paramètres enregistrés, l'historique, les journaux, les fichiers en quarantaine et les sauvegardes `.reg`. Cela s'applique uniquement au profil de l'utilisateur actuel ; les données de récupération machine sous `%ProgramData%\RBU-Recovery-v1` ne sont pas supprimées — supprimez les lots sélectionnés avec `rbu quarantine purge BATCH_ID --machine --yes` depuis une session élevée.
- Lorsqu'une autre installation de RBU est enregistrée ou détient une commande de l'Explorateur ou un marqueur PATH, le nettoyage préserve les données utilisateur partagées. Seul le programme de mise à jour récupère les sessions de mise à jour abandonnées.
- **Portable / Scoop :** `rbu self-clean --dry-run` prévisualise les suppressions. Exécutez `rbu self-clean --cache-only --yes` pour effacer les caches d'exécution de RBU (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) et les fichiers `.tmp` d'écriture atomique (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`), ou `rbu self-clean --all --yes` pour supprimer aussi toutes les données utilisateur enregistrées par RBU. `rbu self-clean --all` supprime uniquement les données RBU de l'utilisateur actuel ; les lots de récupération machine sous `%ProgramData%\RBU-Recovery-v1` ne sont pas supprimés — supprimez explicitement les lots sélectionnés avec `rbu quarantine purge BATCH_ID --machine --yes` dans une session élevée.

## Démarrage rapide

### Interface graphique

Exécutez `rbu-gui.exe`. Utilisez la barre latérale pour rechercher, filtrer, grouper ou ajouter des balises aux applications, sélectionnez toutes celles à supprimer au fil de vos recherches, puis cliquez sur **Désinstaller** (ou **Désinstaller en mode silencieux** / **Désinstallation forcée**).

Ouvrez directement un fichier, un dossier ou un raccourci avec `rbu-gui.exe --target-path <path>`, ou déposez-le sur `rbu-gui.exe`. Activez, pour l'utilisateur actuel, le menu **Désinstaller avec RBU dans l'Explorateur** dans **Paramètres → Intégration de l'explorateur**.

| Raccourci | Action |
| --- | --- |
| `Ctrl+F` | Placer le focus sur la recherche |
| `F5` | Relancer l'analyse des applications |
| `Ctrl+A` | Sélectionner toutes les applications visibles |
| `Up` / `Down` / `Space` | Parcourir les lignes / cocher ou décocher la case (ou capturer la **Fenêtre cible** armée) |
| `Delete` | Ouvrir l'assistant de désinstallation pour la sélection |
| `Esc` | Annuler la **Fenêtre cible** ou fermer la fenêtre modale active |

### CLI

Les listes `.bcul` simples acceptent au maximum 4,096 entrées. Les importations trop volumineuses échouent dans leur ensemble. Fournissez l'ID exact d'une application installée lorsqu'un nom est ambigu. L'interface graphique exclut les applications protégées lors de la sélection de préréglages.

Exécutez `rbu --help` ou `rbu <command> --help` pour afficher toutes les options.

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

Pour les mises à jour portables, le JSON indique `handed_off: true` lorsque l'utilitaire démarre. La CLI laisse `applied` à false tant que l'installation n'est pas confirmée. Lors d'une commande `rbu update --check --json` ultérieure, `last_portable_result` affiche le dernier résultat enregistré pour cette installation, s'il est disponible.

**Codes de sortie :** `0` succès · `1` échec/annulation · `2` erreur d'utilisation · `3` succès partiel · `4` redémarrage requis.

<details>
<summary>Contrat technique de la CLI (vérifications de signature, commandes Windows, migration de scripts)</summary>

**Vérifications de signature.** Les vérifications en arrière-plan de l'interface graphique et `--verify-signatures` utilisent la vérification Authenticode hors ligne, y compris les catalogues Windows. Le statut JSON `valid` exclut les vérifications de révocation ; l'ancienne valeur `valid_offline` est interprétée comme `valid`. Ajoutez `--verify-revocation` pour demander les vérifications de révocation de la chaîne Windows, qui peuvent contacter des autorités de certification. Les vérifications réussies signalent `valid_with_revocation`. `unsigned` signifie qu'aucune signature n'a été trouvée, tandis que `unchecked` signifie qu'aucun verdict n'a été obtenu. Relancez l'analyse si un exécutable inspecté change avant son lancement.

**Commandes Windows.** RBU exécute des désinstalleurs EXE natifs. Les noms nus sont résolus uniquement s'ils correspondent à un EXE situé dans System32 ou PATH. WinGet et Chocolatey exigent leurs exécutables natifs. Les installations Scoop ne disposant que d'un lanceur CMD ou PowerShell sont ignorées. Les fichiers BAT, CMD, PS1 et MSI ne peuvent pas être lancés directement. Les désinstallations MSI utilisent msiexec.exe. Pour un hook personnalisé de confiance, indiquez explicitement un EXE d'interpréteur et examinez la commande avant de l'approuver dans l'assistant.

**Migration de scripts.** Prévisualisez avec `--dry-run`, puis remplacez cette option par `--yes` pour autoriser `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge` ou `self-clean`. Pour les restaurations HKLM élevées, utilisez `rbu quarantine restore BATCH_ID --machine --yes`. Une confirmation manquante quitte avec le code 2 sans invite. Conservez le même mode pour les deux exécutions. La CLI utilise `--quiet` par défaut et ignore les applications sans commande silencieuse. Utilisez `--interactive` pour exécuter le désinstalleur normal du fournisseur. Les tubes et `--json` n'affectent que la sortie. Les applications ignorées renvoient le code 3, même pendant la prévisualisation. Consultez le `plan` et le rapport de nettoyage avant l'exécution. Les composants Windows nécessitent une élévation et le nettoyage au redémarrage nécessite aussi des droits d'administrateur. Les exigences propres aux fournisseurs et les verrous actifs peuvent encore modifier le résultat.

</details>

<details>
<summary>Examiner les résidus et restaurer les sauvegardes de démarrage</summary>

Utilisez le chercheur de résidus pour effectuer une recherche par nom d'application une fois l'application supprimée.
Décochez une case pour conserver un fichier précis. RBU ignore les dossiers qu'il ne peut pas lister
entièrement. Utilisez **Ouvrir le dossier** pour les inspecter dans l'Explorateur. En ligne de commande,
`--remove-junk` conserve les données d'application sauf si vous ajoutez `--include-app-data`.
Le seuil de confiance et les contrôles des chemins partagés s'appliquent toujours.

Les résidus de documents personnels et de fichiers de sauvegarde sont signalés pour examen, désélectionnés par défaut et ignorés sauf s'ils sont sélectionnés explicitement. Le tableau `scan-junk` de la CLI les marque dans la colonne `REVIEW` et en explique la raison dans `REASON`.

Avant de supprimer une entrée de démarrage, RBU enregistre une copie dans un lot de quarantaine
sous `%LOCALAPPDATA%\rbu\quarantine` (ou `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
pour les entrées machine dans une session élevée). La suppression s'arrête si la copie
échoue. Gardez ces lots privés : ils peuvent contenir des arguments de commande et des définitions de tâches.

- Restaurez une sauvegarde de démarrage depuis **Historique** dans l'interface graphique, ou en CLI
  en recherchant son identifiant de lot avec `rbu quarantine list` puis en exécutant
  `rbu quarantine restore <BATCH_ID> --yes` (prévisualisez d'abord avec `--dry-run`).
- Pour les entrées de démarrage machine capturées dans une session élevée, exécutez
  `rbu quarantine restore <BATCH_ID> --machine --yes` en tant qu'administrateur
  (prévisualisez d'abord avec `--dry-run`).
- La restauration recrée les valeurs Run/RunOnce dans leur vue d'origine du registre,
  les tâches planifiées ou les fichiers/raccourcis du dossier Démarrage sans écraser
  les entrées existantes.

</details>

## Compiler depuis les sources

Nécessite Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK et PowerShell. La création du programme d'installation télécharge une copie portable d'Inno Setup 6.7.1 et vérifie le SHA-256 épinglé avant l'extraction.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Utilisez la même cible pour la compilation et l'empaquetage. Pour ARM64, remplacez `x86_64` par `aarch64` dans le triplet de cible et dans le répertoire source. Pour générer les paquets de publication dans `dist\` :

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>Mesures des trames</summary>

Exécutez les deux sondes de 5,000 entrées indépendamment dans le profil de test Windows. Chacune enregistre la médiane de 12 trames egui sans affichage après l'échauffement. Mesurez séparément l'ensemble de travail maximal de chaque exécutable de test. Les résultats incluent la mise en page et la préparation des formes, à l'exclusion de la présentation GPU.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

Le journal en direct affiche les 1,024 derniers messages. L'option « Copier le journal » exporte toute l'exécution.

</details>

---
<a id="license"></a>

## Licence

Distribué sous double licence [MIT](../../LICENSE-MIT) ou [Apache-2.0](../../LICENSE-APACHE), à votre choix.
