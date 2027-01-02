<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Windows सॉफ़्टवेयर को बल्क अनइंस्टॉल करें, अवशेष साफ़ करें और अपने PC को साफ़ रखें।</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Windows 10 और 11 (x64 और Arm64) के लिए Bulk Crap Uninstaller का तेज़, नेटिव Rust पुनर्लेखन।</p>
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
    <strong>हिन्दी</strong> ·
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

RBU, [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller) का एक स्वतंत्र, क्लीन-रूम Rust पुनर्लेखन है। यह स्वयं-निहित नेटिव बाइनरी के रूप में आता है (कोई .NET रनटाइम नहीं, कोई WebView2 नहीं, कोई पृष्ठभूमि सेवा नहीं, कोई टेलीमेट्री नहीं), और इसमें Fluent शैली वाला `egui` डेस्कटॉप ऐप तथा एक ही इंजन साझा करने वाला स्क्रिप्ट-योग्य CLI दोनों शामिल हैं।

> [!NOTE]
> RBU, BCU से प्रेरित है, परंतु Klocman या BCU परियोजना से इसका संबंध नहीं है और न ही यह उनके द्वारा समर्थित है।

## स्क्रीनशॉट

| डार्क | लाइट |
| --- | --- |
| ![RBU डार्क थीम](../../assets/screenshot-dark.png) | ![RBU लाइट थीम](../../assets/screenshot-light.png) |

<details>
<summary>अधिक स्क्रीन (स्टार्टअप प्रबंधक, अवशेष, सेटिंग्स)</summary>

| स्टार्टअप प्रबंधक | अवशेष विज़ार्ड | सेटिंग्स |
| --- | --- | --- |
| ![स्टार्टअप प्रबंधक](../../assets/screenshot-startup-dark.png) | ![अवशेष विज़ार्ड](../../assets/screenshot-leftovers-dark.png) | ![सेटिंग्स](../../assets/screenshot-settings-dark.png) |

</details>

### RBU और BCU की तुलना

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## मुख्य विशेषताएँ

- **11-भाषा GUI:** English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia और Русский के लिए शून्य-निर्भरता लाइव स्विचिंग, स्क्रिप्ट फ़ॉन्ट फ़ॉलबैक और अरबी RTL समर्थन के साथ।
- **14 स्रोतों से समानांतर खोज:** रजिस्ट्री (HKLM/HKCU 32- और 64-बिट), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, अनाथ ऐप्स और कस्टम पोर्टेबल फ़ोल्डर — साथ ही वैकल्पिक रूप से चालू किए जाने वाले Windows फ़ीचर और अपडेट।
- **आधुनिक Fluent UI:** चार-क्षेत्रीय लेआउट, स्टार्टअप प्रबंधक, समूहीकृत वर्चुअलाइज़्ड तालिका, डिस्क-फ़ुटप्रिंट ट्रीमैप, स्लाइड-ओवर इंस्पेक्टर, रैंकित खोज और बिना झिलमिलाहट वाले डार्क/लाइट/सिस्टम थीम।
- **स्मार्ट बल्क और बलपूर्वक अनइंस्टॉल:** इंटरैक्टिव-प्राथमिकता वाला क्रम, वैकल्पिक समानांतर गैर-MSI रन, Chromium-सजग एक्ज़िट जाँच, प्री/पोस्ट हुक, **पुनः प्रयास करें** / **अटके ऐप को समाप्त करें** और खराब अनइंस्टॉलर के लिए **बलपूर्वक अनइंस्टॉल**।
- **सुरक्षित अवशेष और क्वारंटीन सफ़ाई:** समीक्षा सुरक्षा-नियमों के साथ विश्वास-स्कोर आधारित फ़ाइल और रजिस्ट्री सफ़ाई, SHA-256 सत्यापित क्वारंटीन, रीसायकल बिन फ़ॉलबैक और प्रमाणीकृत `.reg` बैकअप।
- **तेज़ ट्रायाज और पावर टूल्स:** हस्ताक्षर जाँच, डिस्क-उपयोग कैश, क्रॉस-सर्च चयन, टैग, **लक्ष्य विंडो** मिलान, `.rbul`/`.bcul` प्रीसेट, एक्सप्लोरर संदर्भ मेनू, अनइंस्टॉल इतिहास और सत्यापित अपडेट।

## सुरक्षा सर्वप्रथम

संवेदनशील विवरण साझा करने से पहले [निजी रिपोर्टिंग मार्गदर्शन](../../SECURITY.md) पढ़ें। सामान्य सुधारों के लिए [योगदान मार्गदर्शन](../../CONTRIBUTING.md) देखें।

- **डिज़ाइन के अनुसार बिना अधिकार बढ़ाए शुरू होता है** — केवल सभी उपयोगकर्ताओं वाले ऐप्स, HKLM कुंजियाँ हटाते समय या पुनर्स्थापना बिंदु बनाते समय ही अधिकार बढ़ाएँ। वैकल्पिक **सेटिंग्स → सामान्य → हमेशा व्यवस्थापक के रूप में लॉन्च करें** विकल्प GUI खुलने पर UAC का अनुरोध करता है; रद्द करने पर बिना अधिकार बढ़ाए जारी रहता है।
- **क्वारंटीन:** उसी खाते और उसी अधिकार-स्तर से पुनर्स्थापित करें। सामान्य सत्र उपयोगकर्ता डेटा के लिए `%LOCALAPPDATA%\rbu\quarantine` का उपयोग करते हैं। बढ़े हुए अधिकारों वाले सत्र `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine` का उपयोग करते हैं। पुराने उपयोगकर्ता बैच बढ़े हुए अधिकारों के साथ पुनर्स्थापित नहीं किए जा सकते। अलग-अलग वॉल्यूम की सफ़ाई के लिए रीसायकल बिन में पुष्ट स्थानांतरण आवश्यक है। `%ProgramData%\RBU-Recovery-v1\<SID>` के अंतर्गत मशीन रिकवरी डेटा `/PURGEDATA` या `rbu self-clean --all` द्वारा कभी नहीं हटाया जाता; चयनित मशीन बैच को बढ़े हुए अधिकारों वाले सत्र में स्पष्ट रूप से `rbu quarantine purge BATCH_ID --machine --yes` से हटाएँ।
- **रजिस्ट्री बैकअप:** HKCU को बिना अधिकार बढ़ाए पुनर्स्थापित करें। HKLM के लिए, बैच को व्यवस्थापक के रूप में देखें और `rbu quarantine restore BATCH_ID --machine --yes` से पुष्टि करें। पुनर्स्थापना रजिस्ट्री दृश्य को सुरक्षित रखती है और समान मानों को छोड़ देती है। परस्पर विरोधी मान प्रभावित फ़ाइल को वापस पुरानी स्थिति में लाते हैं।
- **कड़े सुरक्षा-नियम:** सिस्टम-पथ डिनाइलिस्ट, साझा-अवशेष सुरक्षा, सामान्य-नाम गार्ड और संरक्षित, सिस्टम, Store/AppX, गेम-लॉन्चर, MSI तथा सिस्टम-रूट प्रविष्टियों के लिए बलपूर्वक अनइंस्टॉल पर सख़्त रोक।
- **मेमोरी सुरक्षा:** `rbu-core`, `rbu-cli` और `rbu-gui` में `#![forbid(unsafe_code)]` लागू है; सभी Win32/WinRT FFI `rbu-win32` में अलग रखा गया है।
<a id="installation"></a>

## इंस्टॉलेशन

नवीनतम रिलीज़ [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest) से डाउनलोड करें:

| प्लेटफ़ॉर्म | इंस्टॉलर | पोर्टेबल ZIP |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **इंस्टॉलर:** प्रति-उपयोगकर्ता (व्यवस्थापक के बिना) या सभी-उपयोगकर्ता इंस्टॉल, वैकल्पिक शॉर्टकट और `PATH` में `rbu` जोड़ने का समर्थन करता है।
- **पोर्टेबल:** एक्सट्रैक्ट करें और `rbu-gui.exe` या `rbu.exe` चलाएँ।
- **अपडेट:** स्वचालित इंस्टॉलेशन SHA-256 की जाँच करता है और मानक Program Files निर्देशिका में GitHub CLI के साथ उसी रिलीज़ वर्कफ़्लो और टैग के लिए GitHub बिल्ड प्रमाणीकरण का प्रयास करता है। `RBU_REQUIRE_ATTESTATION=1` के बिना, अनुपस्थित या अप्रमाणित CLI चेतावनी के साथ प्रमाणीकरण छोड़ देता है। प्रमाणीकरण सत्यापन विफल होने पर, या `RBU_REQUIRE_ATTESTATION=1` होने पर अनुपस्थित या अप्रमाणित CLI होने पर, अपडेट अस्वीकार कर दिया जाता है।

> [!WARNING]
> Authenticode हस्ताक्षर वैकल्पिक हैं। Windows SmartScreen गैर-हस्ताक्षरित बिल्ड के बारे में चेतावनी दे सकता है। चेकसम फ़ाइल परिवर्तनों का पता लगाता है। नीचे दिए गए प्रमाणीकरण से उत्पत्ति सत्यापित करें।

<details>
<summary>मेंटेनर रिलीज़ और हस्ताक्षर चेकलिस्ट</summary>

**मेंटेनर।** नया वर्ज़न टैग बनाने से पहले मुख्य शाखा के CI रन, जिसमें रिलीज़ परीक्षण भी शामिल हैं, के ठीक उसी उम्मीदवार कमिट पर पास होने की प्रतीक्षा करें। रिपॉज़िटरी नियमों में रिलीज़ टैग को संपादन और हटाने से सुरक्षित रखें। विफल रिलीज़ के कमिट बदलने पर नए टैग की आवश्यकता होती है। रिलीज़ पर हस्ताक्षर करने के लिए `RBU_SIGNING_PFX` (base64 PFX) और `RBU_SIGNING_PASSWORD` को Actions सीक्रेट के रूप में कॉन्फ़िगर करें। गैर-हस्ताक्षरित रिलीज़ को रोकने के लिए रिपॉज़िटरी वेरिएबल `RBU_REQUIRE_SIGNATURE=true` सेट करें। हस्ताक्षर केवल टैग पर चलते हैं। प्रकाशक टैग की फिर से जाँच करता है और प्रकाशन से पहले हर ड्राफ़्ट एसेट के डाइजेस्ट की तुलना करता है।

</details>

### रिलीज़ की उत्पत्ति सत्यापित करें

डाउनलोड के SHA-256 की तुलना `SHA256SUMS.txt` में उसी सटीक फ़ाइल नाम वाली प्रविष्टि से करें। मेल होने पर स्थानीय प्रति की पुष्टि होती है। बिल्ड की उत्पत्ति जाँचने के लिए अपेक्षित रिपॉज़िटरी, वर्कफ़्लो और वर्ज़न टैग के विरुद्ध प्रमाणीकरण सत्यापित करें। अपने डाउनलोड किए गए वर्ज़न और फ़ाइल नाम को उसके स्थान पर रखें।

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

सत्यापन विफल होने पर इंस्टॉलेशन से पहले रुक जाएँ। स्वचालित अपडेटर केवल इस परियोजना का रिलीज़ चैनल स्वीकार करता है। इंस्टॉल किए गए अनइंस्टॉलरों पर Authenticode जाँचें रिलीज़ उत्पत्ति से अलग हैं।

### अनइंस्टॉल और सफ़ाई

- **Inno Setup इंस्टॉल:** RBU को Windows सेटिंग्स से अनइंस्टॉल करें, या मौन अनइंस्टॉल के लिए अनइंस्टॉलर को `/VERYSILENT /PURGEDATA` के साथ चलाएँ, जो सहेजी गई सेटिंग्स, अनइंस्टॉल इतिहास, लॉग, क्वारंटीन की गई फ़ाइलें और `.reg` बैकअप भी हटाता है। यह केवल वर्तमान उपयोगकर्ता प्रोफ़ाइल पर लागू होता है; `%ProgramData%\RBU-Recovery-v1` के अंतर्गत मशीन रिकवरी डेटा नहीं हटाया जाता—बढ़े हुए अधिकारों वाले सत्र से चयनित बैच `rbu quarantine purge BATCH_ID --machine --yes` से हटाएँ।
- जब कोई अन्य RBU इंस्टॉलेशन पंजीकृत हो या किसी एक्सप्लोरर कमांड या PATH मार्कर का स्वामी हो, तो सफ़ाई साझा उपयोगकर्ता डेटा सुरक्षित रखती है। केवल अपडेटर ही परित्यक्त अपडेट सत्रों को पुनः प्राप्त करता है।
- **पोर्टेबल / Scoop:** `rbu self-clean --dry-run` हटाने का पूर्वावलोकन दिखाता है। RBU के रनटाइम कैश (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) और एटॉमिक-राइट `.tmp` फ़ाइलें (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`) साफ़ करने के लिए `rbu self-clean --cache-only --yes` चलाएँ, या सहेजा गया सारा RBU उपयोगकर्ता डेटा भी हटाने के लिए `rbu self-clean --all --yes` चलाएँ। `rbu self-clean --all` केवल वर्तमान उपयोगकर्ता का RBU डेटा हटाता है; `%ProgramData%\RBU-Recovery-v1` के अंतर्गत मशीन रिकवरी बैच नहीं हटाए जाते—बढ़े हुए अधिकारों वाले सत्र में चयनित बैच स्पष्ट रूप से `rbu quarantine purge BATCH_ID --machine --yes` से हटाएँ।

## त्वरित शुरुआत

### GUI

`rbu-gui.exe` चलाएँ। साइडबार से ऐप्स खोजें, फ़िल्टर करें, समूहित करें या टैग करें, सभी खोजों में जो कुछ भी आप हटाना चाहते हैं उसे चुनें और **अनइंस्टॉल करें** पर क्लिक करें (या **मौन रूप से अनइंस्टॉल करें** / **बलपूर्वक अनइंस्टॉल करें**)।

`rbu-gui.exe --target-path <path>` के साथ कोई फ़ाइल, फ़ोल्डर या शॉर्टकट सीधे खोलें, या उसे `rbu-gui.exe` पर ड्रॉप करें। **सेटिंग्स → एक्सप्लोरर एकीकरण** में प्रति-उपयोगकर्ता **एक्सप्लोरर में RBU से अनइंस्टॉल करें** मेनू सक्षम करें।

| शॉर्टकट | क्रिया |
| --- | --- |
| `Ctrl+F` | खोज पर फ़ोकस करें |
| `F5` | ऐप्स पुनः स्कैन करें |
| `Ctrl+A` | सभी दृश्य ऐप्स चुनें |
| `Up` / `Down` / `Space` | पंक्तियों में नेविगेट करें / चेकबॉक्स टॉगल करें (या सशस्त्र **लक्ष्य विंडो** को कैप्चर करें) |
| `Delete` | चयन के लिए अनइंस्टॉल विज़ार्ड खोलें |
| `Esc` | **लक्ष्य विंडो** रद्द करें या सक्रिय मोडल बंद करें |

### CLI

सादी `.bcul` सूचियाँ अधिकतम 4,096 प्रविष्टियाँ स्वीकार करती हैं। सीमा से बड़े इम्पोर्ट पूरे रूप से विफल होते हैं। नाम अस्पष्ट होने पर सटीक इंस्टॉल किया गया ID दें। GUI प्रीसेट चयनों से संरक्षित ऐप्स को बाहर रखता है।

पूर्ण विकल्पों के लिए `rbu --help` या `rbu <command> --help` चलाएँ।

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

पोर्टेबल अपडेट के लिए, हेल्पर शुरू होने पर JSON `handed_off: true` रिपोर्ट करता है। जब तक इंस्टॉलेशन की पुष्टि नहीं हो सकती, CLI `applied` को false रखता है। बाद के `rbu update --check --json` में, यदि उपलब्ध हो, `last_portable_result` उस इंस्टॉलेशन का अंतिम दर्ज परिणाम दिखाता है।

**एग्ज़िट कोड:** `0` सफलता · `1` विफलता/निरस्त · `2` उपयोग त्रुटि · `3` आंशिक सफलता · `4` रीबूट आवश्यक।

<details>
<summary>CLI तकनीकी अनुबंध (हस्ताक्षर जाँच, Windows कमांड, स्क्रिप्ट माइग्रेशन)</summary>

**हस्ताक्षर जाँच।** GUI की पृष्ठभूमि जाँचें और `--verify-signatures` ऑफ़लाइन Authenticode सत्यापन का उपयोग करते हैं, जिसमें Windows कैटलॉग भी शामिल हैं। JSON स्थिति `valid` में निरस्तीकरण जाँचें शामिल नहीं हैं; लेगेसी मान `valid_offline` को `valid` के रूप में पढ़ा जाता है। Windows श्रृंखला निरस्तीकरण जाँचें माँगने के लिए `--verify-revocation` जोड़ें; ये जाँचें प्रमाणपत्र प्राधिकारियों से संपर्क कर सकती हैं। सफल जाँचें `valid_with_revocation` रिपोर्ट करती हैं। `unsigned` का अर्थ है कोई हस्ताक्षर नहीं मिला, जबकि `unchecked` का अर्थ है कोई निर्णय नहीं मिला। निरीक्षण की गई निष्पादन-योग्य फ़ाइल लॉन्च से पहले बदल जाए तो पुनः स्कैन करें।

**Windows कमांड।** RBU नेटिव EXE अनइंस्टॉलर चलाता है। बिना पथ वाले नाम केवल System32 या PATH के EXE पर हल होते हैं। WinGet और Chocolatey को अपनी नेटिव निष्पादन-योग्य फ़ाइलें चाहिए। केवल CMD या PowerShell शिम वाले Scoop इंस्टॉलेशन छोड़ दिए जाते हैं। BAT, CMD, PS1 और MSI फ़ाइलें सीधे लॉन्च नहीं की जा सकतीं। MSI हटाने में msiexec.exe का उपयोग होता है। विश्वसनीय कस्टम हुक के लिए, इंटरप्रेटर EXE का नाम स्पष्ट रूप से दें और विज़ार्ड में अनुमोदित करने से पहले कमांड की समीक्षा करें।

**स्क्रिप्ट माइग्रेशन।** `--dry-run` से पूर्वावलोकन करें, फिर `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge` या `self-clean` को अधिकृत करने के लिए उसे `--yes` से बदलें। बढ़े हुए अधिकारों वाले HKLM पुनर्स्थापनों के लिए `rbu quarantine restore BATCH_ID --machine --yes` का उपयोग करें। पुष्टि न मिलने पर बिना कोई संकेत दिखाए कोड 2 के साथ बाहर निकलता है। दोनों रनों में एक ही मोड रखें। CLI डिफ़ॉल्ट रूप से `--quiet` का उपयोग करता है और बिना मौन कमांड वाले ऐप्स को छोड़ देता है। विक्रेता का सामान्य अनइंस्टॉलर चलाने के लिए `--interactive` का उपयोग करें। पाइप और `--json` केवल आउटपुट को प्रभावित करते हैं। छोड़े गए ऐप्स पूर्वावलोकन के दौरान भी कोड 3 लौटाते हैं। चलाने से पहले `plan` और सफ़ाई रिपोर्ट की समीक्षा करें। Windows सिस्टम घटकों के लिए अधिकार बढ़ाना आवश्यक है और रीबूट पर सफ़ाई के लिए भी व्यवस्थापक अधिकार चाहिए। विक्रेता-विशिष्ट आवश्यकताएँ और लाइव लॉक परिणाम को फिर भी बदल सकते हैं।

</details>

<details>
<summary>अवशेषों की समीक्षा और प्रारंभ बैकअप पुनर्स्थापित करना</summary>

ऐप हट जाने के बाद अवशेष खोजक का उपयोग करके ऐप के नाम से खोजें।
किसी विशिष्ट फ़ाइल को रखने के लिए चेकबॉक्स का टिक हटाएँ। RBU उन फ़ोल्डरों को छोड़ देता है जिनकी पूरी सूची
वह नहीं बना सकता। उन्हें एक्सप्लोरर में देखने के लिए **फ़ोल्डर खोलें** का उपयोग करें। कमांड लाइन पर,
`--remove-junk` एप्लिकेशन डेटा रखता है, जब तक आप `--include-app-data` न जोड़ें।
विश्वास स्तर की सीमा और साझा पथ जाँचें फिर भी लागू होती हैं।

व्यक्तिगत दस्तावेज़ और सेव-फ़ाइल अवशेष समीक्षा के लिए चिह्नित किए जाते हैं, डिफ़ॉल्ट रूप से अनचुने रहते हैं और स्पष्ट रूप से चुनने तक छोड़ दिए जाते हैं। CLI `scan-junk` तालिका उन्हें `REVIEW` कॉलम में चिह्नित करती है और `REASON` में कारण बताती है।

किसी प्रारंभ प्रविष्टि को हटाने से पहले, RBU उसकी एक प्रति क्वारंटीन बैच में
`%LOCALAPPDATA%\rbu\quarantine` के अंतर्गत (या बढ़े हुए अधिकारों वाले सत्र में पूरे कंप्यूटर
की प्रविष्टियों के लिए `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine` में) सहेजता है।
प्रति बनाने में विफलता होने पर हटाना रुक जाता है। इन बैचों को निजी रखें—इनमें कमांड आर्ग्युमेंट
और कार्य परिभाषाएँ हो सकती हैं।

- GUI में **इतिहास** से स्टार्टअप बैकअप पुनर्स्थापित करें, या CLI से `rbu quarantine list`
  द्वारा बैच ID खोजकर `rbu quarantine restore <BATCH_ID> --yes` चलाएँ (पहले `--dry-run`
  के साथ पूर्वावलोकन देखें)।
- बढ़े हुए अधिकारों वाले सत्र में सहेजी गई मशीन-व्यापी स्टार्टअप प्रविष्टियों के लिए, प्रशासक के रूप में
  `rbu quarantine restore <BATCH_ID> --machine --yes` चलाएँ (पहले `--dry-run` के साथ पूर्वावलोकन देखें)।
- पुनर्स्थापना मौजूदा प्रविष्टियों को ओवरराइट किए बिना Run/RunOnce मानों को उनके मूल रजिस्ट्री दृश्य में,
  शेड्यूल किए गए कार्यों को, या Startup फ़ोल्डर की फ़ाइलों/शॉर्टकट को वापस बनाती है।

</details>

## स्रोत से बिल्ड करना

Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK और PowerShell आवश्यक हैं। इंस्टॉलर बिल्ड Inno Setup 6.7.1 की पोर्टेबल प्रति डाउनलोड करते हैं और एक्सट्रैक्शन से पहले पिन किए गए SHA-256 का सत्यापन करते हैं।

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

कंपाइलेशन और पैकेजिंग के लिए एक ही टारगेट का उपयोग करें। ARM64 के लिए, टारगेट ट्रिपल और स्रोत निर्देशिका दोनों में `x86_64` के स्थान पर `aarch64` रखें। रिलीज़ पैकेज `dist\` में बनाने के लिए:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>फ़्रेम मापन</summary>

Windows परीक्षण प्रोफ़ाइल में दोनों 5,000-प्रविष्टि प्रोब स्वतंत्र रूप से चलाएँ। प्रत्येक वार्म-अप के बाद 12 हेडलेस egui फ़्रेमों की माध्यिका दर्ज करता है। प्रत्येक परीक्षण निष्पादन-योग्य फ़ाइल के शिखर कार्यशील सेट को अलग-अलग मापें। परिणामों में लेआउट और आकृति तैयारी शामिल है, GPU प्रस्तुति को छोड़कर।

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

लाइव लॉग नवीनतम 1,024 संदेश दिखाता है। कॉपी लॉग पूरे रन को निर्यात करता है।

</details>

---
<a id="license"></a>

## लाइसेंस

आपकी पसंद के अनुसार [MIT](../../LICENSE-MIT) या [Apache-2.0](../../LICENSE-APACHE) के अंतर्गत दोहरा लाइसेंस प्राप्त है।
