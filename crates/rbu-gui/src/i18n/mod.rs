//! Zero-dependency localization for the RBU desktop UI.
//!
//! # Catalog contract
//!
//! - `en.rs` is the source of truth and holds the exact pre-localization English
//!   chrome strings. Variants are named from their surface plus the English
//!   wording (`Surface_Words`), so the key for a label is found by searching
//!   `en.rs` for that label.
//! - Templates use named placeholders only: existing `{name}` fields keep their
//!   names; former positional `{}` arguments became `{0}`, `{1}`, ... Rendered
//!   English is byte-for-byte what `format!` produced before localization.
//! - `fill` replaces placeholders in a single pass. Unknown placeholders stay
//!   verbatim and replacement values are never rescanned.
//! - Every non-English catalog must return a real translation for every key
//!   (never `UNTRANSLATED`) and must keep the same placeholder names as English
//!   for each key. `catalogs_are_fully_translated` and
//!   `translated_catalogs_match_english_placeholders` enforce both.
//! - `t()` returns `&'static str` and performs no allocation, so table and
//!   virtualized row loops can call it every frame.
//! - Arabic: epaint shapes each paragraph left-to-right without UAX #9 BiDi, so
//!   `arabic_display` pre-reverses embedded LTR units and prefixes each RTL line
//!   with U+061C ALM so the shaper selects RTL. `t()` caches that form for static
//!   strings and `fill()` applies it after substitution. Compose mixed-direction
//!   text from raw pieces (`raw_t`/`fill_raw`) and call `display_text` once on
//!   the finished string. epaint wraps paragraphs in visual glyph order, so
//!   multi-line Arabic copy uses explicit `\n` paragraph breaks. `is_rtl` is
//!   exposed for future layout mirroring.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Sentinel returned by a catalog that has not been translated yet.
pub const UNTRANSLATED: &str = "__UNTRANSLATED__";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiLanguage {
    #[default]
    En,
    Uk,
    ZhCn,
    Tr,
    Hi,
    Es,
    Ar,
    Fr,
    Pt,
    Id,
    Ru,
}

/// Every supported language in picker order.
pub const ALL: &[UiLanguage] = &[
    UiLanguage::En,
    UiLanguage::Uk,
    UiLanguage::ZhCn,
    UiLanguage::Tr,
    UiLanguage::Hi,
    UiLanguage::Es,
    UiLanguage::Ar,
    UiLanguage::Fr,
    UiLanguage::Pt,
    UiLanguage::Id,
    UiLanguage::Ru,
];

impl UiLanguage {
    /// Stable code used by persistence and the CLI (`en`, `zh-cn`, ...).
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Uk => "uk",
            Self::ZhCn => "zh-cn",
            Self::Tr => "tr",
            Self::Hi => "hi",
            Self::Es => "es",
            Self::Ar => "ar",
            Self::Fr => "fr",
            Self::Pt => "pt",
            Self::Id => "id",
            Self::Ru => "ru",
        }
    }

    /// Parses a stable code, trimming surrounding whitespace and ignoring case.
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.trim();
        ALL.iter()
            .copied()
            .find(|lang| lang.code().eq_ignore_ascii_case(code))
    }

    /// Native name for the language picker. The theme installs Arabic and
    /// Devanagari fallbacks unconditionally, so every endonym renders even when
    /// English is the active UI language.
    pub const fn endonym(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Uk => "Українська",
            Self::ZhCn => "简体中文",
            Self::Tr => "Türkçe",
            Self::Hi => "हिन्दी",
            Self::Es => "Español",
            Self::Ar => "العربية",
            Self::Fr => "Français",
            Self::Pt => "Português",
            Self::Id => "Bahasa Indonesia",
            Self::Ru => "Русский",
        }
    }

    /// True for right-to-left languages (Arabic only).
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Ar)
    }
}

impl Serialize for UiLanguage {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

impl<'de> Deserialize<'de> for UiLanguage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Unknown, null or non-string values fall back to English. This must not
        // fail: a deserialization error becomes a load warning, and `save_state`
        // refuses to write the whole settings file while a warning is present.
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(value.as_str().and_then(Self::from_code).unwrap_or_default())
    }
}

/// Strongly typed user-facing string. Variants are grouped by surface prefix
/// (`TopBar_*`, `Sidebar_*`, `WizardOptions_*`, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TextKey {
    ActionsAppHidden,
    ActionsAppProtectedFromBulkUninstall,
    ActionsAppsHidden,
    ActionsAppsUnhidden,
    ActionsAppUnhidden,
    ActionsChooseARbulPresetOrBculList,
    ActionsChooseWhereToSaveTheRbulPreset,
    ActionsComputingTheUninstallerSHA256,
    ActionsCopiedToClipboard,
    ActionsCustomQuietFlagsCleared,
    ActionsCustomQuietFlagsSaved,
    ActionsFindingTheDroppedLnkOrFolderS,
    ActionsForceUninstallIsUnavailableForTheSelected,
    ActionsMatchingApps,
    ActionsPresetAppliedMatchedAppSSelected,
    ActionsPresetAppliedMatchedAppSSelectedAmbiguous,
    ActionsPresetHasNoInstalledAppsToSelect,
    ActionsPresetNotAppliedAmbiguousReferenceSNeed,
    ActionsPresetSkippedProtectedAppSAndAmbiguous,
    ActionsProtected,
    ActionsProtectedAppsAreNotQueued,
    ActionsProtectedAppsCannotBeForceUninstalled,
    ActionsProtectionRemoved,
    ActionsReadingTheWindowUnderTheCursor,
    ActionsSelectedAppSSkippedProtectedAndAmbiguous,
    ActionsSelectOneOrMoreAppsForForce,
    ActionsSelectOneOrMoreAppsToExport,
    ActionsShowing,
    ActionsShowing2,
    ActionsShowingClearedFiltersToRevealIt,
    ActionsShowingClearedFiltersToRevealIt2,
    ActionsThatApplicationIsNoLongerInThe,
    ActionsThatStartupEntryIsNoLongerIn,
    ActionsTheEngineWorkerIsNotRunning,
    ActionsTheEngineWorkerIsNotRunning2,
    ActionsVerifyingTheSignatureOf,
    BottomBarAdmin,
    BottomBarCreateRestorePointIsOffForNew,
    BottomBarCreateRestorePointIsOnForNew,
    BottomBarEnabledStartupItems,
    BottomBarF5RescanCtrlFSearch,
    BottomBarHiddenShown,
    BottomBarQuietModeIsOffForNewUninstall,
    BottomBarQuietModeIsOnForNewUninstall,
    BottomBarRestartWithAdministratorRightsForMachineWide,
    BottomBarRestorePoint,
    BottomBarRunningWithAdministratorRights,
    BottomBarSelected,
    BottomBarSelectedOnDisk,
    BottomBarShownStartupItemsEnabled,
    BottomBarShownTotal,
    BottomBarShownTotal2,
    BottomBarViewSelectedApps,
    BottomBarWaitForTheCurrentOperationToFinish,
    CommonActiveFilters,
    CommonAdministrator,
    CommonAdvanced,
    CommonAnyField,
    CommonApplication,
    CommonAuthenticodeStatusHasNotBeenCheckedYet,
    CommonBack,
    CommonBoot,
    CommonCancel,
    CommonCancelled,
    CommonCancelScan,
    CommonCertificate,
    CommonChocolatey,
    CommonClear,
    CommonClearAll,
    CommonClearEveryActiveFilter,
    CommonClearSelection,
    CommonClose,
    CommonCOLORLEGEND,
    CommonCommand,
    CommonContains,
    CommonCopy,
    CommonCopyCmd,
    CommonCreateRestorePoint,
    CommonCustomQuietFlags,
    CommonDark,
    CommonDeleted,
    CommonDisable,
    CommonDisabled,
    CommonDryRun,
    CommonEditTagsNote,
    CommonEmptyFolder,
    CommonEnable,
    CommonEnabled,
    CommonEpic,
    CommonExact,
    CommonExit,
    CommonExportSelected,
    CommonFailed,
    CommonFindLeftovers,
    CommonFolder,
    CommonForceUninstall,
    CommonGroup,
    CommonHideApp,
    CommonInstallDate,
    CommonInteractive,
    CommonInvalid,
    CommonInvalidUninstallers,
    CommonKeep,
    CommonLeftovers,
    CommonLeftoverScanDepth,
    CommonLight,
    CommonLikelyAppData,
    CommonLikelyCache,
    CommonLoadingStartupEntries,
    CommonModerate,
    CommonName,
    CommonNewPrograms,
    CommonNext,
    CommonNoExitCode,
    CommonNone,
    CommonOpenBackupFolder,
    CommonOpenFolder,
    CommonOpenInRegedit,
    CommonOrphaned,
    CommonPath,
    CommonPending,
    CommonProtectApp,
    CommonProtected,
    CommonPublisher,
    CommonQuarantined,
    CommonQuiet,
    CommonQuietMode,
    CommonRebootRequired,
    CommonRecycled,
    CommonRegex,
    CommonRegistry,
    CommonRegistryKey,
    CommonRemovalUnconfirmed,
    CommonRemove,
    CommonRemoveEntries,
    CommonRemoveEntry,
    CommonRemoveFilter,
    CommonRescan,
    CommonRestartAsAdmin,
    CommonRetry,
    CommonReviewUninstalling,
    CommonRunning,
    CommonSafe,
    CommonScanningInstalledApps,
    CommonScheduledForReboot,
    CommonScoop,
    CommonScope,
    CommonSearchWeb,
    CommonSettings,
    CommonSigned,
    CommonSigner,
    CommonSize,
    CommonSkipped,
    CommonSource,
    CommonStartup,
    CommonStartupCommand,
    CommonStartupEntries,
    CommonStatus,
    CommonSteam,
    CommonSucceeded,
    CommonSystem,
    CommonTampered,
    CommonTargetMissing,
    CommonTargetWindowCancelled,
    CommonText,
    CommonText2,
    CommonTheme,
    CommonTheUninstallerIsNotCodeSigned,
    CommonTheUninstallerSignatureIsInvalid,
    CommonTheUninstallerWasModifiedAfterItWas,
    CommonTimedOut,
    CommonUbisoft,
    CommonUnchecked,
    CommonUnhideApp,
    CommonUninstall,
    CommonUninstallApp,
    CommonUninstallCommand,
    CommonUninstallDefaults,
    CommonUninstallQuietly,
    CommonUnknown,
    CommonUnknownPublisher,
    CommonUnprotectApp,
    CommonUnsigned,
    CommonVerifiedThroughAWindowsCatalog,
    CommonVerifySignature,
    CommonVersion,
    CommonViewSelectedApps,
    CommonWindowsFeature,
    CommonWindowsFeatures,
    CommonWindowsUpdate,
    CommonWindowsUpdates,
    CommonWinget,
    DeadRegistryAnInstallFolderStillExistsOnlyThe,
    DeadRegistryATimestampedRegBackupIsWrittenTo,
    DeadRegistryOfEntriesRemoved,
    DeadRegistryRemoveDeadRegistryEntries,
    DeadRegistryRemoveDeadRegistryEntry,
    DeadRegistryRemovingEntriesAndWritingBackups,
    DeadRegistryRemovingMachineWideHKLMRegistryEntriesRequires,
    DeadRegistryRemovingTheKeysClearsTheseEntriesFrom,
    DeadRegistryText,
    DeadRegistryWindowsReportsForTheseEntriesRemovingThe,
    EventsAddedPortableFolder,
    EventsCopiedTheUninstallerSHA256ToThe,
    EventsCouldNotPurgeQuarantineBatch,
    EventsCouldNotRestoreQuarantineBatch,
    EventsFolderSelectionCancelled,
    EventsItemSCouldNotBeRestoredConflicts,
    EventsLoadedApps,
    EventsLoadedTotalApps,
    EventsMatchingAppSUnresolved,
    EventsNoInstalledAppMatches,
    EventsNoInstalledAppMatches2,
    EventsNoInstalledAppMatches3,
    EventsNoInstalledAppMatchesTheDroppedItem,
    EventsPermanentlyDeletedQuarantinedFileS,
    EventsPresetLoadCancelled,
    EventsPresetSaveCancelled,
    EventsPresetSaved,
    EventsPurgedFileSItemSCouldNot,
    EventsQuarantineBatchPurgedButHistoryCouldNot,
    EventsRemovedDeadRegistryEntries,
    EventsRestoredFileSRegistryBackupSStartup,
    EventsScanCancelled,
    EventsSucceededFailed,
    EventsText,
    EventsText2,
    EventsThatPortableFolderIsAlreadyRegistered,
    EventsTheEngineWorkerStoppedRestartRBUBefore,
    EventsTheLeftoverScannerIsUnavailable,
    EventsWindowsComponents,
    ExportAppSelected,
    ExportBrowse,
    ExportCouldNotOpenTheFileDialog,
    ExportExport,
    ExportExportSelectedApps,
    ExportSaveTo,
    ExportSelectOneOrMoreAppsFirst,
    ExportStateAppIDs,
    ExportStateChooseAFileNameForTheExport,
    ExportStateOneAppIDPerLineReadyFor,
    ExportStateOneRowPerAppWithFormulaSafe,
    ExportStateTheExportPathMustBeAbsolute,
    ExportStateTheExportPathMustNameAFile,
    ExportStateTheFileDialogDidNotComplete,
    ExportStateTheFileNameMustEndIn,
    ExportStateTheSameShapeAsRbuExportJson,
    ExportWriteTheSelectionToThisFile,
    FiltersBloatware,
    FiltersCaution,
    FiltersDrive,
    FiltersOrphanedExcluded,
    FiltersSource,
    FiltersStoreAppX,
    FiltersStoreAppXExcluded,
    FiltersSystemAppsIncluded,
    FiltersTag,
    Grouping100MB1GB,
    Grouping10100MB,
    Grouping10MB,
    Grouping1GB,
    GroupingNewOrUpdatedStoreApps,
    GroupingOtherPrograms,
    GroupingRevocationChecked,
    GroupingSignedOffline,
    GroupingUnknownInstallDate,
    GroupingUnknownSize,
    History1ItemWentToTheRecycleBin,
    HistoryACachedRegistryBackupIsAvailableFor,
    HistoryBackup,
    HistoryClearFilter,
    HistoryClearHistory,
    HistoryCompletedUninstallsAndDeadRegistryRemovalsAppear,
    HistoryConfirmClear,
    HistoryConfirmDelete,
    HistoryConfirmRestore,
    HistoryConfirmUnverifiedRestore,
    HistoryCouldNotClearUninstallHistory,
    HistoryCouldNotDeleteThisQuarantineBatch,
    HistoryCouldNotRestoreThisQuarantineBatch,
    HistoryDateUTC,
    HistoryDeadEntry,
    HistoryDeadUninstallRegistryKeyRemovedNoApp,
    HistoryDeletedFileSRegistryBackupSStartup,
    HistoryDeleteEveryRecordedRemovalTheAppsAre,
    HistoryDeleteQuarantine,
    HistoryDeleting,
    HistoryEsc,
    HistoryEstimatedSize,
    HistoryEstimatedSizeRemoved,
    HistoryEstSize,
    HistoryFilterHistory,
    HistoryImportManifestVerifiedRegistryBackupsWithReg,
    HistoryItemSAlreadyExistAtTheDestination,
    HistoryItemsWentToTheRecycleBinAnd,
    HistoryLockedLeftoversAreQueuedForDeletionAt,
    HistoryNextBackupStage,
    HistoryNoEntriesMatchThisFilter,
    HistoryNothingIsLeftToRestoreInThis,
    HistoryNoUninstallHistoryYet,
    HistoryOpenBackup,
    HistoryOpenTheBackupFolderInExplorer,
    HistoryOpenTheQuarantineBatchFolderInExplorer,
    HistoryOtherItemSCouldNotBeRestored,
    HistoryOutcome,
    HistoryPermanentlyDeletedFileSRegistryBackupS,
    HistoryPermanentlyDeleteThisBatchNothingCanBe,
    HistoryQuarantineBatch,
    HistoryRecordedRemovals,
    HistoryRecycleBinItemSCannotBeRestored,
    HistoryRegFile,
    HistoryRegistryBackup,
    HistoryRestoreAll,
    HistoryRestoredFileSRegistryBackupSStartup,
    HistoryRestoreEveryQuarantinedItemFilesAlreadyAt,
    HistoryRestoreEveryQuarantinedItemNowExistingFiles,
    HistoryRestoresTheEntireSet,
    HistoryRestoring,
    HistoryStateActive,
    HistoryStateBackupSaved,
    HistoryStateCouldNotParseUninstallHistory,
    HistoryStateCouldNotReadUninstallHistory,
    HistoryStateDeadEntryRemoved,
    HistoryStateFilesSkipped,
    HistoryStateGhostApp,
    HistoryStateNoRestorableItems,
    HistoryStatePartialCleanup,
    HistoryStatePartiallyRestored,
    HistoryStateRebootScheduled,
    HistoryStateRegistryBackup,
    HistoryStateRegistryBackups,
    HistoryStateRestored,
    HistoryStateStartupFolder,
    HistoryStateStartupItem,
    HistoryStateStartupItems,
    HistoryStateText,
    HistoryStateUninstalled,
    HistoryStateUninstallHistoryVersionIsNewerThanSupported,
    HistoryStoredBesideGuiStateJson,
    HistoryTheAppUninstalledButAtLeastOne,
    HistoryTheUninstallerFailedNothingWasReclaimed,
    HistoryThisQuarantineBatchIsMissingItsDirectoryNo,
    HistoryThisQuarantineBatchIsNotAccessibleRunRbu,
    HistoryThisQuarantineBatchIsUnavailableItsManifest,
    HistoryTryADifferentApplicationPublisherSourceOr,
    HistoryUninstallHistory,
    HistoryUnverifiedBackupThisFolderHasNoSHA,
    HistoryUnverifiedLegacyBackupNoSHA256Manifest,
    HistoryWaitingForTheCurrentOperationToFinish,
    InspectorAddTagsNote,
    InspectorAppendedToTheResolvedUninstallerNeverPassed,
    InspectorApplyFlags,
    InspectorArchitecture,
    InspectorCachedHMinAgoPressF5To,
    InspectorCatalogSigned,
    InspectorCheckingTheUninstallerSignature,
    InspectorCheckTheAuthenticodeSignatureOfTheUninstaller,
    InspectorCloseDetails,
    InspectorCopyTheSHA256OfTheUninstaller,
    InspectorCopyUninstallCommand,
    InspectorDeleteTheOrphanedUninstallRegistryKey,
    InspectorDiskUsage,
    InspectorExcludedFromBulkUninstallsAndUninstallQueues,
    InspectorExcludeThisAppFromBulkUninstallsAnd,
    InspectorExtraSilentFlags,
    InspectorFileSizes,
    InspectorFixTheFlagsBeforeSaving,
    InspectorFlaggedAsASystemComponent,
    InspectorIncludeThisAppInBulkUninstallsAgain,
    InspectorInstallationDateEstimatedFromWindowsMetadata,
    InspectorInstalled,
    InspectorInstaller,
    InspectorKeepThisAppOutOfTheApplications,
    InspectorLocalUninstallerCandidate,
    InspectorLocalUninstallerCandidateReviewBeforeRunning,
    InspectorLocation,
    InspectorMatchedInstallerBehaviorProfile,
    InspectorMeasuredThisSessionPressF5ToMeasure,
    InspectorMoreUninstallOptions,
    InspectorMultipleLocalUninstallersFoundReviewBeforeRunning,
    InspectorNoLocalUninstallerExecutableWasFound,
    InspectorNoneIdentified,
    InspectorNoNote,
    InspectorNoRegisteredInstallLocation,
    InspectorNoRegistryKeyRecordedForThisApp,
    InspectorNoteTags,
    InspectorNotRecorded,
    InspectorNoUninstallCommandRecorded,
    InspectorOpenInstallFolder,
    InspectorOpenTheUninstallRegistryKey,
    InspectorPackage,
    InspectorPartialMeasurementSomeFilesWereUnavailableOr,
    InspectorPrivateSpace,
    InspectorProgramOther,
    InspectorQuirk,
    InspectorRegedit,
    InspectorRemoveDeadEntry,
    InspectorRemoveTheSavedSilentFlags,
    InspectorReportedSize,
    InspectorReturnThisAppToTheApplicationsList,
    InspectorSaveTheseFlagsForFutureUninstallRuns,
    InspectorSearchTheWebForThisApp,
    InspectorShared,
    InspectorSigner,
    InspectorSigningCertificateIdentity,
    InspectorSilentCommand,
    InspectorSizeEstimate,
    InspectorSkipTheVendorUninstallerAndRemoveEntire,
    InspectorTotalOnDisk,
    InspectorUnhideTheAppToUninstallIt,
    InspectorUniqueFilesPrivateSpaceExcludesKnownShared,
    InspectorUnprotectTheAppToUninstallIt,
    InspectorVerifiedThroughAWindowsCatalogRatherThan,
    InspectorWhetherASilentUninstallCommandIsKnown,
    NotesCustomNote,
    NotesLocalOnlyLabelsStoredWithThisApp,
    NotesLocalTagSavedWithThisAppS,
    NotesNote,
    NotesNotesAreStoredByStableAppId,
    NotesSafetyBloatwareTags,
    NotesSave,
    OnboardingCreateARestorePointByDefault,
    OnboardingDisplaysTheProportionalDiskUsageStripAbove,
    OnboardingFinish,
    OnboardingLocalSafetyTagsLiveInAnApp,
    OnboardingMakeRBUYours,
    OnboardingNewUninstallRunsStartWithTheseChoices,
    OnboardingQuietModeByDefault,
    OnboardingQuietModeRestorePointTreemapClassicRow,
    OnboardingReadyWhenYouAre,
    OnboardingRequestsAWindowsRestorePointBeforeA,
    OnboardingSetUpRBU,
    OnboardingShowTheDiskFootprintTreemap,
    OnboardingSkip,
    OnboardingStepOf,
    OnboardingTheseChoicesAreSavedNowAndCan,
    OnboardingTintsWholeRowsByStatusInsteadOf,
    OnboardingUseClassicBCURowTinting,
    OnboardingUsesSilentUninstallFlagsWhenTheInstaller,
    OnboardingYourStartingSetup,
    OverlaysCouldNotResolveRbuGuiExe,
    OverlaysCouldNotUpdateTheExplorerContextMenu,
    OverlaysCustomNoteAndTagsSaved,
    OverlaysExplorerContextMenuEnabledForThisUser,
    OverlaysExplorerContextMenuRemoved,
    PersistCouldNotSaveSettings,
    PersistCouldNotSaveUninstallHistory,
    PersistDeadRegistry,
    PresetsAmbiguousReferences,
    PresetsApplyingSelectsTheMatchedAppsAndUpdates,
    PresetsApplyPreset,
    PresetsLoadPreset,
    PresetsMatchedApps,
    PresetsMissingFromThisPC,
    PresetsNoInstalledAppsMatchThisPreset,
    PresetsNoInstalledAppsMatchThisPresetNothing,
    PresetsNoUniquelyMatchedInstalledAppsResolveThe,
    PresetsPresetAppReferenceSMatchedMultipleInstalled,
    PresetsPresetId,
    PresetsResolveAmbiguousPresetEntriesBeforeApplying,
    PresetsText,
    PresetsUnmatchedRules,
    PresetsUnsupportedOrCommandTargetingRuleSWere,
    RestartCouldNotResolveLOCALAPPDATA,
    RestartSelectedAppsAreNoLongerAvailableReview,
    RestartSelectionChangedMissingOrProtectedAfterElevation,
    RestartSelectionTooLargeForRestart,
    SearchQueryRegexPatternIsTooLongCharactersMaximum,
    SelectedClearEverySelectedAppIncludingOffFilter,
    SelectedDeselect,
    SelectedEstimatedSize,
    SelectedFiltered,
    SelectedFocusInInspector,
    SelectedHiddenByTheCurrentSearchOrFilters,
    SelectedOnDisk,
    SelectedPrivateDiskUseIncludingMatchedData,
    SelectedSelectedApps,
    SelectedShowingOnlySelectedAppsClickToShow,
    SelectedShowInTheInspector,
    SelectedShowOnlySelectedAppsForThisSession,
    SelectedShowSelectedOnly,
    SettingsAddFolder,
    SettingsAdvancedLocationsAreAlwaysListedForReview,
    SettingsAlsoCheckCommonFilesShellFoldersAnd,
    SettingsAlwaysLaunchAsAdministrator,
    SettingsAppearance,
    SettingsAutomaticallyEndLockingProcesses,
    SettingsAutoUsesYourDefaultBrowserSOwn,
    SettingsBackUpSelectedRegistryKeysBeforeDeletion,
    SettingsChooseAFolderInTheWindowsDialog,
    SettingsChooseAFolderToScanForPortable,
    SettingsClassicBCURowTinting,
    SettingsCleanedLeftoversCanBeRestoredFromUninstall,
    SettingsCleanUpRegistryLeftovers,
    SettingsCloseSettings,
    SettingsCloseSettingsEsc,
    SettingsCommaOrSemicolonSeparatedFolderNamesOr,
    SettingsCompletionAlerts,
    SettingsCurrentUserOnlyNoAdministratorRightsTurns,
    SettingsDone,
    SettingsExcludeFolders,
    SettingsExplorerIntegration,
    SettingsExtraFoldersScannedForPortableAppsRemoving,
    SettingsFixTheInvalidUninstallHookBeforeClosing,
    SettingsFlashesTheRBUTaskbarButtonOnceWhen,
    SettingsFlashTaskbarWhenFinished,
    SettingsFolderNameOrGamesOld,
    SettingsFolderPickerIsOpen,
    SettingsFoldersToDescendBelowTheRoot1,
    SettingsFourNonMSIUninstallersInParallel,
    SettingsGeneral,
    SettingsIncludeSubfolders,
    SettingsKeepUndoCopiesInQuarantine,
    SettingsLeftoverDisposal,
    SettingsLeftoversSafety,
    SettingsLetsYouRestoreAllFromUninstallHistory,
    SettingsMaximumDepth,
    SettingsMSIInstallersAlwaysRunOneAtA,
    SettingsNewUninstallRunsStartWithThisChoice,
    SettingsNewUninstallRunsStartWithThisChoice2,
    SettingsNoCustomPortableFoldersYet,
    SettingsOneUninstallerAtATime,
    SettingsOnlyExactInstallFoldersAndExactUninstall,
    SettingsParallelNonMSIUninstallers,
    SettingsPerUserOnlyHKCUAddsRBUS,
    SettingsPlayCompletionChime,
    SettingsPlaysTheWindowsNotificationSoundOnceWhen,
    SettingsPortableAppFolders,
    SettingsPortableHooks,
    SettingsPostUninstallCommand,
    SettingsPowershellExeFileAfterPs1,
    SettingsPowershellExeFileBeforePs1,
    SettingsPreUninstallCommand,
    SettingsPrivileges,
    SettingsPromptsForWindowsAdministratorApprovalWhenRBU,
    SettingsRegistryCleanup,
    SettingsRelaunchThisSessionWithAdministratorRightsImmediately,
    SettingsRequestAdministratorPrivilegesAutomaticallyOnEveryLaunch,
    SettingsRestartAsAdminNow,
    SettingsRunsOnlyWhenYouConfigureACommand,
    SettingsScanFoldersBelowThisRootAsApp,
    SettingsStateBing,
    SettingsStateBrave,
    SettingsStateCouldNotParseGUISettings,
    SettingsStateCouldNotReadGUISettings,
    SettingsStateDefaultBrowserAuto,
    SettingsStateDuckDuckGo,
    SettingsStateGoogle,
    SettingsStateGUIStateVersionIsNewerThanSupported,
    SettingsText,
    SettingsTheStandardAppDataShortcutTaskAndPublisher,
    SettingsThreeNonMSIUninstallersInParallel,
    SettingsTintWholeRowsByStatusInsteadOf,
    SettingsTriggeredOnceWhenANonDryRun,
    SettingsTwoNonMSIUninstallersInParallel,
    SettingsUninstallExecution,
    SettingsUninstallHooks,
    SettingsUninstallWithRBUInExplorer,
    SettingsWebSearch,
    SettingsWebSearchEngine,
    SidebarApps,
    SidebarAppsMatchTheCurrentSearchAndFilters,
    SidebarClearFilters,
    SidebarDesktopPackageManagers,
    SidebarExcludeEntriesFlaggedAsSystemComponents,
    SidebarGROUPBY,
    SidebarHideSystem,
    SidebarIncludeMicrosoftStoreAppXPackages,
    SidebarIncludeOrphanedApps,
    SidebarIncludeRemovableWindowsUpdatesUninstallRequiresAdministrator,
    SidebarIncludeWindowsOptionalFeaturesUninstallRequiresAdministrator,
    SidebarInstalledFilesOrRegistryEntriesWithoutA,
    SidebarInvalidSearch,
    SidebarInvert,
    SidebarIsExcludedClickToIncludeIt,
    SidebarMissingOrUnusableUninstallerDanger,
    SidebarNoValidSignatureWarning,
    SidebarOnly,
    SidebarProtectedAppsAreNeverBulkSelectedOr,
    SidebarQUICKFILTERS,
    SidebarRegisteredAppsWhoseUninstallerExecutableIsMissing,
    SidebarResetVisibilityQuickFiltersSourceAndDrive,
    SidebarSearchAppsPublishersPaths,
    SidebarSearchError,
    SidebarShowOnly,
    SidebarShowOnlyAppsOn,
    SidebarShowOnlyAppsThatDoNotMatch,
    SidebarShowOnlyAppsWhoseUninstallerIsUnsigned,
    SidebarShowOnlyProtectedApps,
    SidebarStoreApps,
    SidebarStoreGameLaunchers,
    SidebarSystemComponents,
    SidebarToggleTheDriveFilter,
    SidebarToggleTheSourceFilter,
    SidebarValidDigitalSignatureSuccess,
    SidebarYourCustomTagsTaggedRightClickAn,
    SidebarYOURTAGS,
    SortStore,
    StartupChrome1MachineWideEntryNeedsAdministrator,
    StartupChromeAdjustTheSearchOrClearTheFilter,
    StartupChromeClearSearchAndFilters,
    StartupChromeMachineWideEntriesNeedAdministrator,
    StartupChromeMissingStartupCommand,
    StartupChromeNoRunKeysStartupFolderItemsOr,
    StartupChromeNoStartupEntriesFound,
    StartupChromeNoStartupEntriesMatch,
    StartupChromeRelaunchRBUElevatedToReachMachineWide,
    StartupChromeReloadingStartupEntries,
    StartupChromeReloadStartupEntriesF5,
    StartupChromeRemoveEntries,
    StartupChromeReviewRemovalOfStartupEntriesWithoutRunning,
    StartupChromeReviewUninstalling,
    StartupChromeSelectStartupEntriesToRemove,
    StartupChromeStartEverySelectedEntryWithWindows,
    StartupChromeStartupWarnings,
    StartupChromeStopEverySelectedEntryFromStartingWith,
    StartupChromeTargetNotFound,
    StartupConfirmAfterRemovalRBUScansForUnusedLaunchers,
    StartupConfirmAndMore,
    StartupConfirmRBUSavesACopyInLOCALAPPDATABu,
    StartupConfirmRemove,
    StartupConfirmRemoveStartupEntries,
    StartupConfirmRemoveStartupEntry,
    StartupConfirmThisRemovesTheSelectedEntriesIncludingStartup,
    StartupInspectorAfterRemovalReviewTheLauncherFilesFor,
    StartupInspectorAnEntryOperationIsRunning,
    StartupInspectorCopyTheStartupCommand,
    StartupInspectorEntry,
    StartupInspectorGoToApp,
    StartupInspectorGoToInApplications,
    StartupInspectorLocationRegistryKey,
    StartupInspectorMachineEveryUser,
    StartupInspectorNoInstalledAppCouldBeMatched,
    StartupInspectorOpenRegeditAt,
    StartupInspectorOpenTheFolderThatHoldsThisCommand,
    StartupInspectorOwningApp,
    StartupInspectorRemoveStartupEntry,
    StartupInspectorRestartRBUAsAdministratorToRemoveMachine,
    StartupInspectorReviewRemovingThisEntryWithoutRunningAn,
    StartupInspectorStartupCommand,
    StartupInspectorUserThisUser,
    StartupRestartRBUAsAdministratorToChangeMachine,
    StartupSidebarClearFilters,
    StartupSidebarDisabled,
    StartupSidebarDisabledEntriesCarryNoStatusRail,
    StartupSidebarEnabled,
    StartupSidebarEnabledEntriesCarryAGreenStatusRail,
    StartupSidebarEnabledEntriesWithMissingTargetsCarryAn,
    StartupSidebarIsExcludedClickToIncludeIt,
    StartupSidebarSearchStartup,
    StartupSidebarSearchStartupEntries,
    StartupSidebarShowEveryStartupEntryAgain,
    StartupSidebarShowOnly,
    StartupSidebarShowOnlyCurrentUserEntries,
    StartupSidebarShowOnlyEntriesThatAreSwitchedOff,
    StartupSidebarShowOnlyEntriesThatStartWithWindows,
    StartupSidebarShowOnlyEntriesWithStartupWarnings,
    StartupSidebarShowOnlyMachineWideEntries,
    StartupSidebarStartupEntriesMatchTheCurrentSearchAnd,
    StartupSidebarToggleTheSourceFilter,
    StartupSidebarWarning,
    StartupSidebarWarnings,
    StartupState1MachineWideEntry,
    StartupStateClickToOpenInStartupManager,
    StartupStateMachine,
    StartupStateMachineWideEntries,
    StartupStateOff,
    StartupStateOn,
    StartupStateOpenInStartupManager,
    StartupStateRun,
    StartupStateRunOnce,
    StartupStateScope,
    StartupStateSkippedRestartAsAdministratorToChangeThem,
    StartupStateSource,
    StartupStateTask,
    StartupStateText,
    StartupStateUser,
    StartupStateWarnings,
    StartupTableAnEntryOperationIsAlreadyRunning,
    StartupTableApp,
    StartupTableApplicationWhoseInstallFolderContainsThisCommand,
    StartupTableAppliesToEveryUser,
    StartupTableAppliesToThisUser,
    StartupTableDisableThisStartupEntry,
    StartupTableEnableThisStartupEntry,
    StartupTableGoToApp,
    StartupTableLocationKey,
    StartupTableOpenFileLocation,
    StartupTableOwnedBy,
    StartupTableReloadList,
    StartupTableRemoveStartupEntry,
    StartupTableSelectAllShownStartupEntries,
    StartupTableSelectStartupEntry,
    StartupTableSortBy,
    StartupTableStartupSource,
    StartupTableUninstall,
    StartupUninstall,
    TableHeaderSelectAllShownApplications,
    TableHeaderSortByDragToReorder,
    TableHeaderSortByPrivateDiskUseIncludingMatched,
    TableMenuAppID,
    TableMenuClearTag,
    TableMenuColumns,
    TableMenuCopySummary,
    TableMenuCopyTheLowerCaseSHA256Of,
    TableMenuExcludeTheAppFromBulkUninstallsAnd,
    TableMenuHideSelectedApps,
    TableMenuIncludeTheAppInBulkUninstallsAgain,
    TableMenuInstallLocation,
    TableMenuInstallLocation2,
    TableMenuNamePublisherVersionSourceLocationUninstall,
    TableMenuOpenInstallLocation,
    TableMenuRegistryKey,
    TableMenuRemoveDeadRegistryEntries,
    TableMenuRemoveDeadRegistryEntry,
    TableMenuResetColumns,
    TableMenuSelectOneOrMoreAppsFirst,
    TableMenuShowDetails,
    TableMenuTag,
    TableMenuUnhideSelectedApps,
    TableMenuUninstallCommand,
    TableMenuUninstallerSHA256,
    TableMenuVerifyingSignature,
    TableMenuWriteTheSelectedAppsAsAppIDs,
    TableRowsASilentUninstallCommandIsKnown,
    TableRowsASilentUninstallCommandMayWork,
    TableRowsChecking,
    TableRowsEstimatedFromTheLastChangeToThe,
    TableRowsEstimatedFromWhenSteamCreatedTheLocal,
    TableRowsEstimatedFromWhenThePackageFolderWas,
    TableRowsEstimatedInstalledSizeUpdatesCachesAndShared,
    TableRowsMaybe,
    TableRowsNoRegisteredInstallLocation,
    TableRowsNoSizeReported,
    TableRowsNote,
    TableRowsNotLinkedToAnyStartupEntry,
    TableRowsPartialMeasurement,
    TableRowsPrivateSpaceOnDisk,
    TableRowsProgramAndOtherFiles,
    TableRowsProtectedFromBulkUninstall,
    TableRowsSelectApplication,
    TableRowsSharedExcluded,
    TableRowsStoreApp,
    TableRowsSystemComponent,
    TableRowsText,
    TableRowsText2,
    TableRowsTheReportedEstimateIsLargerThanThe,
    TableRowsTheUninstallerRequiresInteraction,
    TableRowsTodayAndThePrevious7Days,
    TableRowsUninstallingMayLeaveDataBehindSeeApp,
    TableRowsVerified,
    TableRowsVerifyingTheAuthenticodeSignatureOfTheUninstaller,
    TableRowsWindowsReportsWhenThisPackageWasInstalled,
    TargetPickerDropALnkShortcutOrAppFolder,
    TargetPickerMoveOverAWindowAndPressSpace,
    ToolbarClearSearch,
    ToolbarCtrlF,
    ToolbarDragOntoAnyOpenWindowToFind,
    ToolbarExport,
    ToolbarExportTheSelectedAppsAsAppIDs,
    ToolbarForce,
    ToolbarForceUninstallIsUnavailableForStoreGame,
    ToolbarHideSidebar,
    ToolbarMoveOverAWindowAndPressSpace,
    ToolbarOpenTheUninstallWizardWithQuietMode,
    ToolbarRescanInstalledAppsF5,
    ToolbarReviewAndUninstallTheSelectedApps,
    ToolbarScanning,
    ToolbarSearchApps,
    ToolbarSearchAppsPublishers,
    ToolbarSelected,
    ToolbarSelected2,
    ToolbarSelectedAppsOnDiskShowSelectedApps,
    ToolbarShowSidebar,
    ToolbarSkipTheVendorUninstallerAndRemoveEntire,
    ToolbarTarget,
    ToolbarTargetArmed,
    ToolbarTargetWindow,
    ToolbarTargetWindowArmed,
    ToolbarText,
    ToolbarUninstall,
    ToolbarWaitForTheScanToFinish,
    ProgramFilesPersonalFiles,
    ProgramFilesPersonalFolder,
    ProgramFilesPersonalFolders,
    ToolsCleanUpProgramFilesFolders,
    ToolsCleanUpProgramFilesFolders2,
    ToolsCloseTheUninstallWizardFirst,
    ToolsConfirmDelete,
    ToolsContainsBinariesOutsideAnAppInstallNot,
    ToolsCreate,
    ToolsCreateANewRestorePoint,
    ToolsCreatingARestorePointRequiresAdministratorPrivileges,
    ToolsCreatingRestorePoint,
    ToolsDeletedPermanently,
    ToolsDeleteSelected,
    ToolsDescription,
    ToolsEmptyUnclaimed,
    ToolsFindFilesRegistryEntriesAndEmptyTask,
    ToolsFindLeftovers,
    ToolsLoadPreset,
    ToolsMovedToTheRecycleBin,
    ToolsNoInstalledAppClaimsThisFolder,
    ToolsNoInstalledApplicationClaimsThisFolder,
    ToolsNoLooseProgramFilesFoldersFound,
    ToolsRemovedFolderS,
    ToolsRemovedFolderSCouldNotBeRemoved,
    ToolsRemovingFoldersUnderProgramFilesRequiresAdministrator,
    ToolsReviewMatchedAndMissingAppsBeforeApplying,
    ToolsSavePreset,
    ToolsSaveTheCurrentSelectionFilteredAppsAs,
    ToolsScanningProgramFiles,
    ToolsSelected,
    ToolsSelectOneOrMoreAppsInThe,
    ToolsStartDiskCleanup,
    ToolsStateRestorePointCreatedSuccessfully,
    ToolsText,
    ToolsTheAppScanIsStillStarting,
    ToolsTheFolderIsEmptyAndCanBe,
    ToolsTools,
    ToolsUnclaimedLeftover,
    ToolsUninstallHistory,
    ToolsUnknownError,
    ToolsWaitForScanningToFinishAndClose,
    ToolsWaitForTheAppScanToFinish,
    TopBarApplications,
    TopBarAppsYouHidFromTheMainList,
    TopBarElevate,
    TopBarFinishTheCurrentUninstallFirst,
    TopBarHidden,
    TopBarHidden2,
    TopBarManageInstalledApplications,
    TopBarManageStartupEntries,
    TopBarRustBulkUninstaller,
    TopBarTheme,
    TopBarUpdate,
    TopBarUpdateAvailableVVOpensTheUpdate,
    TopBarUpdateV,
    TopBarWaitForTheCurrentUninstallRunTo,
    TreemapAcrossApps,
    TreemapApps,
    TreemapAreasScaledForReadabilitySizesAndAre,
    TreemapBalanced,
    TreemapClickToInspectCtrlClickSelects,
    TreemapCollapseDiskFootprint,
    TreemapCompressTileAreasSoSmallInstallsStay,
    TreemapDiskFootprint,
    TreemapEaGames,
    TreemapEpicGames,
    TreemapExcludeGameInstallsFromTheFootprintThe,
    TreemapExpandDiskFootprint,
    TreemapFilteredFootprint,
    TreemapGamesHidden,
    TreemapGogGalaxyGames,
    TreemapHideGames,
    TreemapIotGames,
    TreemapLinear,
    TreemapOfShownFootprint,
    TreemapOriginGames,
    TreemapOther,
    TreemapSteamApp,
    TreemapText,
    TreemapTileAreaIsProportionalToBytes,
    TreemapUbisoftGameLauncherGames,
    UpdateDetectedInstallType,
    UpdateDownloading,
    UpdateDownloadInstall,
    UpdateDownloadRestart,
    UpdateLater,
    UpdateVerified,
    UpdateMissingCli,
    UpdateUnauthenticated,
    UpdateAuthCheckFailed,
    UpdateProceed,
    UpdateLaunchingUpdater,
    UpdateMB,
    UpdateNoReleaseNotesWereProvidedForThis,
    UpdateOpenOnGitHub,
    UpdateReleaseNotes,
    UpdateUpdateAvailable,
    UpdateVerifyingSHA256,
    UpdateVV,
    ViewModelAppX,
    ViewModelBurn,
    ViewModelForceUninstallIsUnavailable,
    ViewModelGameLauncherManagedAppsNeedTheirLauncher,
    ViewModelInnoSetup,
    ViewModelInstallShield,
    ViewModelInvalidSignature,
    ViewModelMaybeQuiet,
    ViewModelMSIInstallsNeedTheNativeWindowsInstaller,
    ViewModelNeutral,
    ViewModelNoInstallLocationIsKnown,
    ViewModelPortable,
    ViewModelProtectedAppsCannotBeForceUninstalled,
    ViewModelSharedOrSystemInstallRootsCannotBe,
    ViewModelSignedOfflineRevocationNotChecked,
    ViewModelSignedRevocationChecked,
    ViewModelSquirrel,
    ViewModelStoreAppXAppsNeedTheNativeUninstaller,
    ViewModelSystemComponentsAreBlocked,
    ViewModelWindowsFeaturesAndUpdatesAreManagedBy,
    Views1App,
    ViewsAdjustTheFiltersOrClearTheSearch,
    ViewsApps,
    ViewsBackToApplications,
    ViewsCheckingSignaturesAndFolderSizesInThe,
    ViewsHiddenApps,
    ViewsHistoryRecovered,
    ViewsHistoryRecoveryExplanation,
    ViewsHistoryRecoveryFailed,
    ViewsHistoryRecoveryTitle,
    ViewsLoadingWindowsFeatures,
    ViewsLoadingWindowsFeaturesAndUpdates,
    ViewsLoadingWindowsUpdates,
    ViewsNoApplicationsFound,
    ViewsNoAppsMatchTheseFilters,
    ViewsNoAppsTaggedAsYet,
    ViewsNoHiddenApps,
    ViewsResetFilters,
    ViewsReturnEveryHiddenAppToApplications,
    ViewsReturnTheSelectedAppsToApplications,
    ViewsRightClickAnyApplicationOrUseThe,
    ViewsRightClickAnyAppOrOpenThe,
    ViewsScanningInstalledApplications,
    ViewsRestoreHistory,
    ViewsRestoreSettings,
    ViewsSettingsRecovered,
    ViewsSettingsRecoveryExplanation,
    ViewsSettingsRecoveryFailed,
    ViewsSettingsRecoveryTitle,
    ViewsStartingEngine,
    ViewsTargetWindowArmedMoveOverAWindow,
    ViewsTheScanDidNotReturnAnyInstalled,
    ViewsUnhideAll,
    ViewsUnhideSelected,
    ViewsUnhideSelected2,
    ViewsWaitForTheScanToFinishBefore,
    ViewsWarnings,
    WindowCloseWindow,
    WindowMaximizeWindow,
    WindowMinimizeWindow,
    WindowRestoreWindow,
    WizardBulkUninstall,
    WizardBulkUninstallFinished,
    WizardComplete,
    WizardConsentConsentIsAboutToTimeOut,
    WizardConsentConsentTimesOutInSeconds,
    WizardConsentEndProcessesAndContinue,
    WizardConsentPid,
    WizardConsentProcessesAreLockingFiles,
    WizardConsentRequestPending,
    WizardConsentSkipApp,
    WizardConsentTheUninstallerForIsWaitingForProcess,
    WizardDoneCleanupAbortedBeforeDeletingCandidatesCheckThe,
    WizardDoneCleanupReport,
    WizardDoneCloseTheProgramsUsingTheseFilesThen,
    WizardDoneItemsKeptByChoiceEachResultRepresents,
    WizardDoneLockedFilesCanStillBeRemoved,
    WizardDoneLockedItemSWillBeRemovedOn,
    WizardDoneLockedLeftoverSWereSkippedBecauseA,
    WizardDoneRegistryBackup,
    WizardDoneRequiresAdministratorPrivilegesRestartRBUAsAdministrator,
    WizardDoneScheduleLockedFileSForDeletionOn,
    WizardDoneSchedulingDeletionOnReboot,
    WizardDoneSkipped,
    WizardDoneTheQueueWasAborted,
    WizardDoneUndoAvailableInUninstallHistory,
    WizardDoneUninstallSummary,
    WizardFilesAndWindowsRegistrations,
    WizardLeftoverContentsContents,
    WizardLeftoverContentsContentsOf,
    WizardLeftoverContentsFile,
    WizardLeftoverContentsNoEntriesShownInThisPreview,
    WizardLeftoverContentsSelect,
    WizardLeftoverContentsShowingOfItemsIncludingTheParentFolder,
    WizardLeftoverContentsType,
    WizardLeftoversAdministratorRequired,
    WizardLeftoversAllAvailableItemsAreSelected,
    WizardLeftoversAllRemainingCandidatesAreBlockedRBUCannot,
    WizardLeftoversAppName,
    WizardLeftoversBackupsSelectSeparately,
    WizardLeftoversBlocked,
    WizardLeftoversCheckFirst,
    WizardLeftoversCheckingFilesFoldersShortcutsAndRegistryEntries,
    WizardLeftoversCheckingFoldersAndRegistrations,
    WizardLeftoversCheckingLaunchersAppDataAndRegistrations,
    WizardLeftoversClean,
    WizardLeftoversCleaningSelectedLeftovers,
    WizardLeftoversCleanupIsInProgress,
    WizardLeftoversCollapseAll,
    WizardLeftoversDetails,
    WizardLeftoversDisableTask,
    WizardLeftoversDisableThisTaskWithoutDeletingIt,
    WizardLeftoversDisabling,
    WizardLeftoversElevatedCleanupUsesAdministratorRecovery,
    WizardLeftoversEnterTheNameOfAnAppYou,
    WizardLeftoversExpandAll,
    WizardLeftoversExtraReviewLocked,
    WizardLeftoversExtraReviewUnlocked,
    WizardLeftoversForceUninstallRunTheVendorUninstallerWas,
    WizardLeftoversIfASelectedLeftoverIsLockedBy,
    WizardLeftoversIncludesAppDataBackupsAndPublicLaunchers,
    WizardLeftoversInScannedFoldersLogicalSize,
    WizardLeftoversItem,
    WizardLeftoversJumpToThisServiceSRegistryKey,
    WizardLeftoversKept,
    WizardLeftoversLikelyLeftovers,
    WizardLeftoversLockingClearsRiskySelectionsBackupsAndPublic,
    WizardLeftoversLockRiskyItems,
    WizardLeftoversLogicalFileSizesCanExceedSpaceFreed,
    WizardLeftoversLogicalSizeSelected,
    WizardLeftoversManualReview,
    WizardLeftoversNameMatchesCanBelongToOtherApps,
    WizardLeftoversNewSearch,
    WizardLeftoversNoAppsUninstalledSuccessfullySoLeftoversWere,
    WizardLeftoversNoItemsAreAvailableForSelection,
    WizardLeftoversNoLeftoverCandidatesFoundForTheApps,
    WizardLeftoversNoMatchingFilesFoldersOrRegistryEntries,
    WizardLeftoversNoMatchingLeftoversFoundInTheLocations,
    WizardLeftoversNoOtherLeftoversFound,
    WizardLeftoversOfSelected,
    WizardLeftoversOnlyAvailableDuringLeftoverReviewAfterAn,
    WizardLeftoversOnlyAvailableForCompleteSelectionsAfterUninstall,
    WizardLeftoversOnlyBlockedOrManualReviewCandidatesRemain,
    WizardLeftoversOpenServices,
    WizardLeftoversOpenTheWindowsServicesConsole,
    WizardLeftoversPermanentlyDeleteThisStartupFileOrShortcut,
    WizardLeftoversPermanentlyRemoveThisStartupRegistration,
    WizardLeftoversPublicLaunchersSelectSeparately,
    WizardLeftoversRBUChecksAppDataBackupsLaunchersRegistry,
    WizardLeftoversRBUSavesACopyInLOCALAPPDATABu,
    WizardLeftoversRBUSavesARegBackupBeforeRemoving,
    WizardLeftoversRefreshLeftoversAndClearSelectionsTheUninstaller,
    WizardLeftoversRegistryCleanupIsOffRBUWillKeep,
    WizardLeftoversRegistryCleanupOff,
    WizardLeftoversRegistryCleanupWasTurnedOffInOptions,
    WizardLeftoversRemoveAndScan,
    WizardLeftoversRemoveEntry,
    WizardLeftoversRemovingStartupEntry,
    WizardLeftoversRequiresAdministratorPrivileges,
    WizardLeftoversRestartRBUAsAdministratorToDisableA,
    WizardLeftoversReviewAppData,
    WizardLeftoversReviewTheSelectedItemsBeforeCleanup,
    WizardLeftoversRiskyItemLockedUseUnlockRiskyItems,
    WizardLeftoversRiskyItemsAreUnlockedReviewEachReason,
    WizardLeftoversScanAgain,
    WizardLeftoversScanFailed,
    WizardLeftoversScheduleLockedItemsForDeletionOnReboot,
    WizardLeftoversSelectAll,
    WizardLeftoversSelectingAFolderIncludesEverythingInsideIt,
    WizardLeftoversSelectLikely,
    WizardLeftoversSelectOnlyLikelyLeftoversThisClearsAll,
    WizardLeftoversSizeNotMeasured,
    WizardLeftoversSomeLeftoverLocationsCouldNotBeScanned,
    WizardLeftoversSomeMachineWideLocationsRequireAdministratorPrivileges,
    WizardLeftoversText,
    WizardLeftoversText2,
    WizardLeftoversText3,
    WizardLeftoversText4,
    WizardLeftoversTheScannerIsUnavailable,
    WizardLeftoversTheseEntriesStillPointToAMissing,
    WizardLeftoversTheStartupManagerIsUnavailable,
    WizardLeftoversTheTaskDefinitionFileIsUnavailable,
    WizardLeftoversTheTaskSScopeCouldNotBe,
    WizardLeftoversThisCandidateHasNoRegistryKey,
    WizardLeftoversThisCandidateIsHandledByItsManual,
    WizardLeftoversTopLevelFoldersRegistryEntriesOtherItems,
    WizardLeftoversUnavailable,
    WizardLeftoversUninstallSFailedLeftoversOnlyCoverApps,
    WizardLeftoversUnlockRiskyItems,
    WizardLeftoversWindowsRegistrations,
    WizardOptions,
    WizardOptionsAllowTheseCustomCommandsForThisRun,
    WizardOptionsAppsHaveNoQuietCommandAndMay,
    WizardOptionsAppSRunWithCustomQuietFlags,
    WizardOptionsBackupsMandatory,
    WizardOptionsConfirmForceUninstallOnTheReviewStep,
    WizardOptionsCustomCommands,
    WizardOptionsForceMode,
    WizardOptionsForceUninstallAlwaysBacksUpRegistryLeftovers,
    WizardOptionsIfABackupFailsRBUStopsThe,
    WizardOptionsLockingProcessesStayOpenEntireReviewedFolders,
    WizardOptionsManagedByWindowsOrNoNativeCommand,
    WizardOptionsNativeUninstallerSkippedQuietOptionsDoNot,
    WizardOptionsOneAppHasNoQuietCommandAnd,
    WizardOptionsRBUBacksUpEachSelectedKeyTo,
    WizardOptionsRegistryLeftoversAreBackedUpAsReg,
    WizardOptionsRequiresAdministratorRightsIfTheRestorePoint,
    WizardOptionsRestorePointCreationNeedsElevationFailureAborts,
    WizardOptionsSafetyAndCleanup,
    WizardOptionsStandardUser,
    WizardOptionsStartUninstall,
    WizardOptionsTurnThisOffToConfirmBeforeRBU,
    WizardOptionsUninstallBehavior,
    WizardOptionsUseASilentCommandWhenAvailableOtherwise,
    WizardOptionsUseSilentUninstallCommandsWhenAvailableOtherwise,
    WizardOptionsVendorUninstallersAreSkippedForThisRun,
    WizardOptionsWhenOffEachLockedAppAsksFor,
    WizardProgress,
    WizardRemoveDeadRegistryEntries,
    WizardReview,
    WizardReviewAfterUninstallReviewLeftoverFilesAndFolders,
    WizardReviewAfterUninstallReviewLeftoverFilesFoldersAnd,
    WizardReviewAndMore,
    WizardReviewCheckFoldersAgain,
    WizardReviewCheckingFolderContentsAndInstalledApps,
    WizardReviewConfirmThatYouUnderstandForceUninstallSkips,
    WizardReviewEntireFolder,
    WizardReviewExcludeThisAppFromThisRunIt,
    WizardReviewForceUninstallSkipsTheVendorUninstallerEntire,
    WizardReviewIAgreeToRemoveTheEntireFolders,
    WizardReviewInstallerIsKnownToBeInteractive,
    WizardReviewLocalUninstaller,
    WizardReviewNoAppsLeftInThisListCancel,
    WizardReviewNoUninstallCommandThisAppWillFail,
    WizardReviewRemoveDeadEntriesInstead,
    WizardReviewRemoveFromList,
    WizardReviewRequiredBeforeAForceUninstallRunCan,
    WizardReviewSelectedApp,
    WizardReviewSelectedApps,
    WizardReviewSkippedAppSThatForceUninstallCannot,
    WizardReviewSkippedProtectedAppSUnprotectAnApp,
    WizardReviewSomeSelectedAppsHaveNoUninstallerExecutable,
    WizardReviewSteamAppsMustBeUninstalledThroughSteam,
    WizardReviewSystemComponentSelected,
    WizardReviewUninstallHandsOffToAnExternalLauncher,
    WizardRunningAbort,
    WizardRunningConfirmAbort,
    WizardRunningCopied,
    WizardRunningCopyLog,
    WizardRunningCopyTheFullUninstallLogToThe,
    WizardRunningElapsed,
    WizardRunningEndProcess,
    WizardRunningEndProcessFor,
    WizardRunningFailed,
    WizardRunningFinishingUninstall,
    WizardRunningInterruptThisUninstallerAndContinueWithThe,
    WizardRunningKeepRunning,
    WizardRunningKeepWaiting,
    WizardRunningLatestMessagesCopyLogIncludesEarlierMessages,
    WizardRunningLiveLog,
    WizardRunningNoApplicationsWereUninstalledLeftoversWereNot,
    WizardRunningOfAppsFinished,
    WizardRunningPreparingUninstall,
    WizardRunningReEnqueueThisFailedAppBoundedManual,
    WizardRunningResults,
    WizardRunningRetry,
    WizardRunningRetryWait,
    WizardRunningReviewLeftovers,
    WizardRunningSkipCurrent,
    WizardRunningStoppingCanLeavePartialInstallations,
    WizardRunningStoppingTheUninstallerCanLeaveAPartial,
    WizardRunningStopRequestedWaitingForTheUninstallerTo,
    WizardRunningStopTheCurrentOperationAndCancelRemaining,
    WizardRunningStopUninstaller,
    WizardRunningUninstallSFailedLeftoversWereOnlyScanned,
    WizardRunningUninstallSWereSkipped,
    WizardRunningUninstallSWereSkippedNoApplicationsWere,
    WizardRunningUseOnlyIfTheUninstallerIsStuck,
    WizardRunningWaitingForWindowsInstallerToFinishThis,
    WizardRunningWakeTheAutomaticRetryWaitImmediately,
    WizardRunningWindowsInstallerMayContinueInTheBackground,
    WizardSelectedAppSArePerMachineInstalls,
    WizardStartupLeftovers,
    WizardStateCleanup,
    WizardStateCreatingRestorePoint,
    WizardStateDryRunStartedForAppS,
    WizardStateEndingLockingProcessEsFor,
    WizardStateFinishedSucceededRebootRequiredFailedSkipped,
    WizardStateForceScanningLeftoversForAppS,
    WizardStateForceUninstallNativeUninstallerSkipped,
    WizardStateLeftoverCleanup,
    WizardStateLeftoverSScheduledForDeletionOnReboot,
    WizardStateMatchedTheRemovedApplication,
    WizardStatePreUninstallHookFailedFor,
    WizardStateQueueStartedWithAppS,
    WizardStateRestorePointCreated,
    WizardStateRestorePointFailed,
    WizardStateRetryInMsAfterExit,
    WizardStateStartingAttempt,
    WizardStateStartingForceUninstallRunSNativeUninstaller,
    WizardStateStartingUninstallS,
    WizardStateStartupCleanup,
    WizardStateText,
    WizardStepOf4,
    WizardText,
    WizardText2,
    WizardUninstallApp,
    WizardUseInteractiveMode,
    ExitCloseRbu,
    ExitWaitForTheCurrentOperationToFinishAndSave,
    ExitStayInRbu,
    ExitFinishAndClose,
    ExitAbortingMayLeavePartialInstallations,
    ExitAbortQueueAndClose,
    CommonCancellingScan,
    ActionsTheWorkerIsNotRunning,
    CommonLoadingLabel,
    SettingsLanguage,
    SidebarVisibility,
    SidebarSources,
    SidebarDrives,
    StartupSidebarStatus,
    StartupSidebarScope,
    HistoryRestoreUnverifiedReg,
    HistoryRestoreReg,
    PresetsBulkCrapUninstallerListMatchedUnmatched,
    PresetsReferencesMatchedAmbiguous,
    PresetsReferencesMatched,
    UpdateProgress,
    NounApp,
    NounApps,
    NounFile,
    NounFiles,
    NounFolder,
    NounFolders,
    NounItem,
    NounItems,
    ToolsEmptyFoldersDescription,
    ToolsRestorePointSystemProtectionNote,
    WizardStepReview,
    WizardStepOptions,
    WizardStepProgress,
    WizardStepLeftovers,
    JunkKindInstallDirectory,
    JunkKindPublisherFolder,
    JunkKindApplicationData,
    JunkKindStartMenuShortcut,
    JunkKindDesktopShortcut,
    JunkKindUninstallRegistryKey,
    JunkKindApplicationRegistryKey,
    JunkKindEmptyRegistryKey,
    JunkKindStaleRegistryValue,
    JunkKindEmptyTaskSchedulerFolder,
    JunkKindScheduledTask,
    JunkKindWindowsService,
    JunkKindCommonFilesFolder,
    JunkKindStartMenuFolder,
    JunkKindDesktopFolder,
    JunkKindQuickLaunchFolder,
    JunkKindSendToFolder,
    JunkKindQuickLaunchShortcut,
    JunkKindSendToShortcut,
    JunkKindSavedGameData,
    ScanWarningRequiresAdministrator,
    ScanWarningAccessDenied,
    ScanWarningIoError,
    ScanWarningTimeout,
    ScanWarningRedirectedFolderSkipped,
    ScanWarningChangedDuringScan,
    ScanWarningScanFailed,
    WizardLeftoversReasonFolderNameMatchesRemovedApplication,
    WizardLeftoversReasonProtectedSharedRegistration,
}

/// Every key, in the same order as declared. Used by the parity tests.
pub const ALL_KEYS: &[TextKey] = &[
    TextKey::ActionsAppHidden,
    TextKey::ActionsAppProtectedFromBulkUninstall,
    TextKey::ActionsAppsHidden,
    TextKey::ActionsAppsUnhidden,
    TextKey::ActionsAppUnhidden,
    TextKey::ActionsChooseARbulPresetOrBculList,
    TextKey::ActionsChooseWhereToSaveTheRbulPreset,
    TextKey::ActionsComputingTheUninstallerSHA256,
    TextKey::ActionsCopiedToClipboard,
    TextKey::ActionsCustomQuietFlagsCleared,
    TextKey::ActionsCustomQuietFlagsSaved,
    TextKey::ActionsFindingTheDroppedLnkOrFolderS,
    TextKey::ActionsForceUninstallIsUnavailableForTheSelected,
    TextKey::ActionsMatchingApps,
    TextKey::ActionsPresetAppliedMatchedAppSSelected,
    TextKey::ActionsPresetAppliedMatchedAppSSelectedAmbiguous,
    TextKey::ActionsPresetHasNoInstalledAppsToSelect,
    TextKey::ActionsPresetNotAppliedAmbiguousReferenceSNeed,
    TextKey::ActionsPresetSkippedProtectedAppSAndAmbiguous,
    TextKey::ActionsProtected,
    TextKey::ActionsProtectedAppsAreNotQueued,
    TextKey::ActionsProtectedAppsCannotBeForceUninstalled,
    TextKey::ActionsProtectionRemoved,
    TextKey::ActionsReadingTheWindowUnderTheCursor,
    TextKey::ActionsSelectedAppSSkippedProtectedAndAmbiguous,
    TextKey::ActionsSelectOneOrMoreAppsForForce,
    TextKey::ActionsSelectOneOrMoreAppsToExport,
    TextKey::ActionsShowing,
    TextKey::ActionsShowing2,
    TextKey::ActionsShowingClearedFiltersToRevealIt,
    TextKey::ActionsShowingClearedFiltersToRevealIt2,
    TextKey::ActionsThatApplicationIsNoLongerInThe,
    TextKey::ActionsThatStartupEntryIsNoLongerIn,
    TextKey::ActionsTheEngineWorkerIsNotRunning,
    TextKey::ActionsTheEngineWorkerIsNotRunning2,
    TextKey::ActionsVerifyingTheSignatureOf,
    TextKey::BottomBarAdmin,
    TextKey::BottomBarCreateRestorePointIsOffForNew,
    TextKey::BottomBarCreateRestorePointIsOnForNew,
    TextKey::BottomBarEnabledStartupItems,
    TextKey::BottomBarF5RescanCtrlFSearch,
    TextKey::BottomBarHiddenShown,
    TextKey::BottomBarQuietModeIsOffForNewUninstall,
    TextKey::BottomBarQuietModeIsOnForNewUninstall,
    TextKey::BottomBarRestartWithAdministratorRightsForMachineWide,
    TextKey::BottomBarRestorePoint,
    TextKey::BottomBarRunningWithAdministratorRights,
    TextKey::BottomBarSelected,
    TextKey::BottomBarSelectedOnDisk,
    TextKey::BottomBarShownStartupItemsEnabled,
    TextKey::BottomBarShownTotal,
    TextKey::BottomBarShownTotal2,
    TextKey::BottomBarViewSelectedApps,
    TextKey::BottomBarWaitForTheCurrentOperationToFinish,
    TextKey::CommonActiveFilters,
    TextKey::CommonAdministrator,
    TextKey::CommonAdvanced,
    TextKey::CommonAnyField,
    TextKey::CommonApplication,
    TextKey::CommonAuthenticodeStatusHasNotBeenCheckedYet,
    TextKey::CommonBack,
    TextKey::CommonBoot,
    TextKey::CommonCancel,
    TextKey::CommonCancelled,
    TextKey::CommonCancelScan,
    TextKey::CommonCertificate,
    TextKey::CommonChocolatey,
    TextKey::CommonClear,
    TextKey::CommonClearAll,
    TextKey::CommonClearEveryActiveFilter,
    TextKey::CommonClearSelection,
    TextKey::CommonClose,
    TextKey::CommonCOLORLEGEND,
    TextKey::CommonCommand,
    TextKey::CommonContains,
    TextKey::CommonCopy,
    TextKey::CommonCopyCmd,
    TextKey::CommonCreateRestorePoint,
    TextKey::CommonCustomQuietFlags,
    TextKey::CommonDark,
    TextKey::CommonDeleted,
    TextKey::CommonDisable,
    TextKey::CommonDisabled,
    TextKey::CommonDryRun,
    TextKey::CommonEditTagsNote,
    TextKey::CommonEmptyFolder,
    TextKey::CommonEnable,
    TextKey::CommonEnabled,
    TextKey::CommonEpic,
    TextKey::CommonExact,
    TextKey::CommonExit,
    TextKey::CommonExportSelected,
    TextKey::CommonFailed,
    TextKey::CommonFindLeftovers,
    TextKey::CommonFolder,
    TextKey::CommonForceUninstall,
    TextKey::CommonGroup,
    TextKey::CommonHideApp,
    TextKey::CommonInstallDate,
    TextKey::CommonInteractive,
    TextKey::CommonInvalid,
    TextKey::CommonInvalidUninstallers,
    TextKey::CommonKeep,
    TextKey::CommonLeftovers,
    TextKey::CommonLeftoverScanDepth,
    TextKey::CommonLight,
    TextKey::CommonLikelyAppData,
    TextKey::CommonLikelyCache,
    TextKey::CommonLoadingStartupEntries,
    TextKey::CommonModerate,
    TextKey::CommonName,
    TextKey::CommonNewPrograms,
    TextKey::CommonNext,
    TextKey::CommonNoExitCode,
    TextKey::CommonNone,
    TextKey::CommonOpenBackupFolder,
    TextKey::CommonOpenFolder,
    TextKey::CommonOpenInRegedit,
    TextKey::CommonOrphaned,
    TextKey::CommonPath,
    TextKey::CommonPending,
    TextKey::CommonProtectApp,
    TextKey::CommonProtected,
    TextKey::CommonPublisher,
    TextKey::CommonQuarantined,
    TextKey::CommonQuiet,
    TextKey::CommonQuietMode,
    TextKey::CommonRebootRequired,
    TextKey::CommonRecycled,
    TextKey::CommonRegex,
    TextKey::CommonRegistry,
    TextKey::CommonRegistryKey,
    TextKey::CommonRemovalUnconfirmed,
    TextKey::CommonRemove,
    TextKey::CommonRemoveEntries,
    TextKey::CommonRemoveEntry,
    TextKey::CommonRemoveFilter,
    TextKey::CommonRescan,
    TextKey::CommonRestartAsAdmin,
    TextKey::CommonRetry,
    TextKey::CommonReviewUninstalling,
    TextKey::CommonRunning,
    TextKey::CommonSafe,
    TextKey::CommonScanningInstalledApps,
    TextKey::CommonScheduledForReboot,
    TextKey::CommonScoop,
    TextKey::CommonScope,
    TextKey::CommonSearchWeb,
    TextKey::CommonSettings,
    TextKey::CommonSigned,
    TextKey::CommonSigner,
    TextKey::CommonSize,
    TextKey::CommonSkipped,
    TextKey::CommonSource,
    TextKey::CommonStartup,
    TextKey::CommonStartupCommand,
    TextKey::CommonStartupEntries,
    TextKey::CommonStatus,
    TextKey::CommonSteam,
    TextKey::CommonSucceeded,
    TextKey::CommonSystem,
    TextKey::CommonTampered,
    TextKey::CommonTargetMissing,
    TextKey::CommonTargetWindowCancelled,
    TextKey::CommonText,
    TextKey::CommonText2,
    TextKey::CommonTheme,
    TextKey::CommonTheUninstallerIsNotCodeSigned,
    TextKey::CommonTheUninstallerSignatureIsInvalid,
    TextKey::CommonTheUninstallerWasModifiedAfterItWas,
    TextKey::CommonTimedOut,
    TextKey::CommonUbisoft,
    TextKey::CommonUnchecked,
    TextKey::CommonUnhideApp,
    TextKey::CommonUninstall,
    TextKey::CommonUninstallApp,
    TextKey::CommonUninstallCommand,
    TextKey::CommonUninstallDefaults,
    TextKey::CommonUninstallQuietly,
    TextKey::CommonUnknown,
    TextKey::CommonUnknownPublisher,
    TextKey::CommonUnprotectApp,
    TextKey::CommonUnsigned,
    TextKey::CommonVerifiedThroughAWindowsCatalog,
    TextKey::CommonVerifySignature,
    TextKey::CommonVersion,
    TextKey::CommonViewSelectedApps,
    TextKey::CommonWindowsFeature,
    TextKey::CommonWindowsFeatures,
    TextKey::CommonWindowsUpdate,
    TextKey::CommonWindowsUpdates,
    TextKey::CommonWinget,
    TextKey::DeadRegistryAnInstallFolderStillExistsOnlyThe,
    TextKey::DeadRegistryATimestampedRegBackupIsWrittenTo,
    TextKey::DeadRegistryOfEntriesRemoved,
    TextKey::DeadRegistryRemoveDeadRegistryEntries,
    TextKey::DeadRegistryRemoveDeadRegistryEntry,
    TextKey::DeadRegistryRemovingEntriesAndWritingBackups,
    TextKey::DeadRegistryRemovingMachineWideHKLMRegistryEntriesRequires,
    TextKey::DeadRegistryRemovingTheKeysClearsTheseEntriesFrom,
    TextKey::DeadRegistryText,
    TextKey::DeadRegistryWindowsReportsForTheseEntriesRemovingThe,
    TextKey::EventsAddedPortableFolder,
    TextKey::EventsCopiedTheUninstallerSHA256ToThe,
    TextKey::EventsCouldNotPurgeQuarantineBatch,
    TextKey::EventsCouldNotRestoreQuarantineBatch,
    TextKey::EventsFolderSelectionCancelled,
    TextKey::EventsItemSCouldNotBeRestoredConflicts,
    TextKey::EventsLoadedApps,
    TextKey::EventsLoadedTotalApps,
    TextKey::EventsMatchingAppSUnresolved,
    TextKey::EventsNoInstalledAppMatches,
    TextKey::EventsNoInstalledAppMatches2,
    TextKey::EventsNoInstalledAppMatches3,
    TextKey::EventsNoInstalledAppMatchesTheDroppedItem,
    TextKey::EventsPermanentlyDeletedQuarantinedFileS,
    TextKey::EventsPresetLoadCancelled,
    TextKey::EventsPresetSaveCancelled,
    TextKey::EventsPresetSaved,
    TextKey::EventsPurgedFileSItemSCouldNot,
    TextKey::EventsQuarantineBatchPurgedButHistoryCouldNot,
    TextKey::EventsRemovedDeadRegistryEntries,
    TextKey::EventsRestoredFileSRegistryBackupSStartup,
    TextKey::EventsScanCancelled,
    TextKey::EventsSucceededFailed,
    TextKey::EventsText,
    TextKey::EventsText2,
    TextKey::EventsThatPortableFolderIsAlreadyRegistered,
    TextKey::EventsTheEngineWorkerStoppedRestartRBUBefore,
    TextKey::EventsTheLeftoverScannerIsUnavailable,
    TextKey::EventsWindowsComponents,
    TextKey::ExportAppSelected,
    TextKey::ExportBrowse,
    TextKey::ExportCouldNotOpenTheFileDialog,
    TextKey::ExportExport,
    TextKey::ExportExportSelectedApps,
    TextKey::ExportSaveTo,
    TextKey::ExportSelectOneOrMoreAppsFirst,
    TextKey::ExportStateAppIDs,
    TextKey::ExportStateChooseAFileNameForTheExport,
    TextKey::ExportStateOneAppIDPerLineReadyFor,
    TextKey::ExportStateOneRowPerAppWithFormulaSafe,
    TextKey::ExportStateTheExportPathMustBeAbsolute,
    TextKey::ExportStateTheExportPathMustNameAFile,
    TextKey::ExportStateTheFileDialogDidNotComplete,
    TextKey::ExportStateTheFileNameMustEndIn,
    TextKey::ExportStateTheSameShapeAsRbuExportJson,
    TextKey::ExportWriteTheSelectionToThisFile,
    TextKey::FiltersBloatware,
    TextKey::FiltersCaution,
    TextKey::FiltersDrive,
    TextKey::FiltersOrphanedExcluded,
    TextKey::FiltersSource,
    TextKey::FiltersStoreAppX,
    TextKey::FiltersStoreAppXExcluded,
    TextKey::FiltersSystemAppsIncluded,
    TextKey::FiltersTag,
    TextKey::Grouping100MB1GB,
    TextKey::Grouping10100MB,
    TextKey::Grouping10MB,
    TextKey::Grouping1GB,
    TextKey::GroupingNewOrUpdatedStoreApps,
    TextKey::GroupingOtherPrograms,
    TextKey::GroupingRevocationChecked,
    TextKey::GroupingSignedOffline,
    TextKey::GroupingUnknownInstallDate,
    TextKey::GroupingUnknownSize,
    TextKey::History1ItemWentToTheRecycleBin,
    TextKey::HistoryACachedRegistryBackupIsAvailableFor,
    TextKey::HistoryBackup,
    TextKey::HistoryClearFilter,
    TextKey::HistoryClearHistory,
    TextKey::HistoryCompletedUninstallsAndDeadRegistryRemovalsAppear,
    TextKey::HistoryConfirmClear,
    TextKey::HistoryConfirmDelete,
    TextKey::HistoryConfirmRestore,
    TextKey::HistoryConfirmUnverifiedRestore,
    TextKey::HistoryCouldNotClearUninstallHistory,
    TextKey::HistoryCouldNotDeleteThisQuarantineBatch,
    TextKey::HistoryCouldNotRestoreThisQuarantineBatch,
    TextKey::HistoryDateUTC,
    TextKey::HistoryDeadEntry,
    TextKey::HistoryDeadUninstallRegistryKeyRemovedNoApp,
    TextKey::HistoryDeletedFileSRegistryBackupSStartup,
    TextKey::HistoryDeleteEveryRecordedRemovalTheAppsAre,
    TextKey::HistoryDeleteQuarantine,
    TextKey::HistoryDeleting,
    TextKey::HistoryEsc,
    TextKey::HistoryEstimatedSize,
    TextKey::HistoryEstimatedSizeRemoved,
    TextKey::HistoryEstSize,
    TextKey::HistoryFilterHistory,
    TextKey::HistoryImportManifestVerifiedRegistryBackupsWithReg,
    TextKey::HistoryItemSAlreadyExistAtTheDestination,
    TextKey::HistoryItemsWentToTheRecycleBinAnd,
    TextKey::HistoryLockedLeftoversAreQueuedForDeletionAt,
    TextKey::HistoryNextBackupStage,
    TextKey::HistoryNoEntriesMatchThisFilter,
    TextKey::HistoryNothingIsLeftToRestoreInThis,
    TextKey::HistoryNoUninstallHistoryYet,
    TextKey::HistoryOpenBackup,
    TextKey::HistoryOpenTheBackupFolderInExplorer,
    TextKey::HistoryOpenTheQuarantineBatchFolderInExplorer,
    TextKey::HistoryOtherItemSCouldNotBeRestored,
    TextKey::HistoryOutcome,
    TextKey::HistoryPermanentlyDeletedFileSRegistryBackupS,
    TextKey::HistoryPermanentlyDeleteThisBatchNothingCanBe,
    TextKey::HistoryQuarantineBatch,
    TextKey::HistoryRecordedRemovals,
    TextKey::HistoryRecycleBinItemSCannotBeRestored,
    TextKey::HistoryRegFile,
    TextKey::HistoryRegistryBackup,
    TextKey::HistoryRestoreAll,
    TextKey::HistoryRestoredFileSRegistryBackupSStartup,
    TextKey::HistoryRestoreEveryQuarantinedItemFilesAlreadyAt,
    TextKey::HistoryRestoreEveryQuarantinedItemNowExistingFiles,
    TextKey::HistoryRestoresTheEntireSet,
    TextKey::HistoryRestoring,
    TextKey::HistoryStateActive,
    TextKey::HistoryStateBackupSaved,
    TextKey::HistoryStateCouldNotParseUninstallHistory,
    TextKey::HistoryStateCouldNotReadUninstallHistory,
    TextKey::HistoryStateDeadEntryRemoved,
    TextKey::HistoryStateFilesSkipped,
    TextKey::HistoryStateGhostApp,
    TextKey::HistoryStateNoRestorableItems,
    TextKey::HistoryStatePartialCleanup,
    TextKey::HistoryStatePartiallyRestored,
    TextKey::HistoryStateRebootScheduled,
    TextKey::HistoryStateRegistryBackup,
    TextKey::HistoryStateRegistryBackups,
    TextKey::HistoryStateRestored,
    TextKey::HistoryStateStartupFolder,
    TextKey::HistoryStateStartupItem,
    TextKey::HistoryStateStartupItems,
    TextKey::HistoryStateText,
    TextKey::HistoryStateUninstalled,
    TextKey::HistoryStateUninstallHistoryVersionIsNewerThanSupported,
    TextKey::HistoryStoredBesideGuiStateJson,
    TextKey::HistoryTheAppUninstalledButAtLeastOne,
    TextKey::HistoryTheUninstallerFailedNothingWasReclaimed,
    TextKey::HistoryThisQuarantineBatchIsMissingItsDirectoryNo,
    TextKey::HistoryThisQuarantineBatchIsNotAccessibleRunRbu,
    TextKey::HistoryThisQuarantineBatchIsUnavailableItsManifest,
    TextKey::HistoryTryADifferentApplicationPublisherSourceOr,
    TextKey::HistoryUninstallHistory,
    TextKey::HistoryUnverifiedBackupThisFolderHasNoSHA,
    TextKey::HistoryUnverifiedLegacyBackupNoSHA256Manifest,
    TextKey::HistoryWaitingForTheCurrentOperationToFinish,
    TextKey::InspectorAddTagsNote,
    TextKey::InspectorAppendedToTheResolvedUninstallerNeverPassed,
    TextKey::InspectorApplyFlags,
    TextKey::InspectorArchitecture,
    TextKey::InspectorCachedHMinAgoPressF5To,
    TextKey::InspectorCatalogSigned,
    TextKey::InspectorCheckingTheUninstallerSignature,
    TextKey::InspectorCheckTheAuthenticodeSignatureOfTheUninstaller,
    TextKey::InspectorCloseDetails,
    TextKey::InspectorCopyTheSHA256OfTheUninstaller,
    TextKey::InspectorCopyUninstallCommand,
    TextKey::InspectorDeleteTheOrphanedUninstallRegistryKey,
    TextKey::InspectorDiskUsage,
    TextKey::InspectorExcludedFromBulkUninstallsAndUninstallQueues,
    TextKey::InspectorExcludeThisAppFromBulkUninstallsAnd,
    TextKey::InspectorExtraSilentFlags,
    TextKey::InspectorFileSizes,
    TextKey::InspectorFixTheFlagsBeforeSaving,
    TextKey::InspectorFlaggedAsASystemComponent,
    TextKey::InspectorIncludeThisAppInBulkUninstallsAgain,
    TextKey::InspectorInstallationDateEstimatedFromWindowsMetadata,
    TextKey::InspectorInstalled,
    TextKey::InspectorInstaller,
    TextKey::InspectorKeepThisAppOutOfTheApplications,
    TextKey::InspectorLocalUninstallerCandidate,
    TextKey::InspectorLocalUninstallerCandidateReviewBeforeRunning,
    TextKey::InspectorLocation,
    TextKey::InspectorMatchedInstallerBehaviorProfile,
    TextKey::InspectorMeasuredThisSessionPressF5ToMeasure,
    TextKey::InspectorMoreUninstallOptions,
    TextKey::InspectorMultipleLocalUninstallersFoundReviewBeforeRunning,
    TextKey::InspectorNoLocalUninstallerExecutableWasFound,
    TextKey::InspectorNoneIdentified,
    TextKey::InspectorNoNote,
    TextKey::InspectorNoRegisteredInstallLocation,
    TextKey::InspectorNoRegistryKeyRecordedForThisApp,
    TextKey::InspectorNoteTags,
    TextKey::InspectorNotRecorded,
    TextKey::InspectorNoUninstallCommandRecorded,
    TextKey::InspectorOpenInstallFolder,
    TextKey::InspectorOpenTheUninstallRegistryKey,
    TextKey::InspectorPackage,
    TextKey::InspectorPartialMeasurementSomeFilesWereUnavailableOr,
    TextKey::InspectorPrivateSpace,
    TextKey::InspectorProgramOther,
    TextKey::InspectorQuirk,
    TextKey::InspectorRegedit,
    TextKey::InspectorRemoveDeadEntry,
    TextKey::InspectorRemoveTheSavedSilentFlags,
    TextKey::InspectorReportedSize,
    TextKey::InspectorReturnThisAppToTheApplicationsList,
    TextKey::InspectorSaveTheseFlagsForFutureUninstallRuns,
    TextKey::InspectorSearchTheWebForThisApp,
    TextKey::InspectorShared,
    TextKey::InspectorSigner,
    TextKey::InspectorSigningCertificateIdentity,
    TextKey::InspectorSilentCommand,
    TextKey::InspectorSizeEstimate,
    TextKey::InspectorSkipTheVendorUninstallerAndRemoveEntire,
    TextKey::InspectorTotalOnDisk,
    TextKey::InspectorUnhideTheAppToUninstallIt,
    TextKey::InspectorUniqueFilesPrivateSpaceExcludesKnownShared,
    TextKey::InspectorUnprotectTheAppToUninstallIt,
    TextKey::InspectorVerifiedThroughAWindowsCatalogRatherThan,
    TextKey::InspectorWhetherASilentUninstallCommandIsKnown,
    TextKey::NotesCustomNote,
    TextKey::NotesLocalOnlyLabelsStoredWithThisApp,
    TextKey::NotesLocalTagSavedWithThisAppS,
    TextKey::NotesNote,
    TextKey::NotesNotesAreStoredByStableAppId,
    TextKey::NotesSafetyBloatwareTags,
    TextKey::NotesSave,
    TextKey::OnboardingCreateARestorePointByDefault,
    TextKey::OnboardingDisplaysTheProportionalDiskUsageStripAbove,
    TextKey::OnboardingFinish,
    TextKey::OnboardingLocalSafetyTagsLiveInAnApp,
    TextKey::OnboardingMakeRBUYours,
    TextKey::OnboardingNewUninstallRunsStartWithTheseChoices,
    TextKey::OnboardingQuietModeByDefault,
    TextKey::OnboardingQuietModeRestorePointTreemapClassicRow,
    TextKey::OnboardingReadyWhenYouAre,
    TextKey::OnboardingRequestsAWindowsRestorePointBeforeA,
    TextKey::OnboardingSetUpRBU,
    TextKey::OnboardingShowTheDiskFootprintTreemap,
    TextKey::OnboardingSkip,
    TextKey::OnboardingStepOf,
    TextKey::OnboardingTheseChoicesAreSavedNowAndCan,
    TextKey::OnboardingTintsWholeRowsByStatusInsteadOf,
    TextKey::OnboardingUseClassicBCURowTinting,
    TextKey::OnboardingUsesSilentUninstallFlagsWhenTheInstaller,
    TextKey::OnboardingYourStartingSetup,
    TextKey::OverlaysCouldNotResolveRbuGuiExe,
    TextKey::OverlaysCouldNotUpdateTheExplorerContextMenu,
    TextKey::OverlaysCustomNoteAndTagsSaved,
    TextKey::OverlaysExplorerContextMenuEnabledForThisUser,
    TextKey::OverlaysExplorerContextMenuRemoved,
    TextKey::PersistCouldNotSaveSettings,
    TextKey::PersistCouldNotSaveUninstallHistory,
    TextKey::PersistDeadRegistry,
    TextKey::PresetsAmbiguousReferences,
    TextKey::PresetsApplyingSelectsTheMatchedAppsAndUpdates,
    TextKey::PresetsApplyPreset,
    TextKey::PresetsLoadPreset,
    TextKey::PresetsMatchedApps,
    TextKey::PresetsMissingFromThisPC,
    TextKey::PresetsNoInstalledAppsMatchThisPreset,
    TextKey::PresetsNoInstalledAppsMatchThisPresetNothing,
    TextKey::PresetsNoUniquelyMatchedInstalledAppsResolveThe,
    TextKey::PresetsPresetAppReferenceSMatchedMultipleInstalled,
    TextKey::PresetsPresetId,
    TextKey::PresetsResolveAmbiguousPresetEntriesBeforeApplying,
    TextKey::PresetsText,
    TextKey::PresetsUnmatchedRules,
    TextKey::PresetsUnsupportedOrCommandTargetingRuleSWere,
    TextKey::RestartCouldNotResolveLOCALAPPDATA,
    TextKey::RestartSelectedAppsAreNoLongerAvailableReview,
    TextKey::RestartSelectionChangedMissingOrProtectedAfterElevation,
    TextKey::RestartSelectionTooLargeForRestart,
    TextKey::SearchQueryRegexPatternIsTooLongCharactersMaximum,
    TextKey::SelectedClearEverySelectedAppIncludingOffFilter,
    TextKey::SelectedDeselect,
    TextKey::SelectedEstimatedSize,
    TextKey::SelectedFiltered,
    TextKey::SelectedFocusInInspector,
    TextKey::SelectedHiddenByTheCurrentSearchOrFilters,
    TextKey::SelectedOnDisk,
    TextKey::SelectedPrivateDiskUseIncludingMatchedData,
    TextKey::SelectedSelectedApps,
    TextKey::SelectedShowingOnlySelectedAppsClickToShow,
    TextKey::SelectedShowInTheInspector,
    TextKey::SelectedShowOnlySelectedAppsForThisSession,
    TextKey::SelectedShowSelectedOnly,
    TextKey::SettingsAddFolder,
    TextKey::SettingsAdvancedLocationsAreAlwaysListedForReview,
    TextKey::SettingsAlsoCheckCommonFilesShellFoldersAnd,
    TextKey::SettingsAlwaysLaunchAsAdministrator,
    TextKey::SettingsAppearance,
    TextKey::SettingsAutomaticallyEndLockingProcesses,
    TextKey::SettingsAutoUsesYourDefaultBrowserSOwn,
    TextKey::SettingsBackUpSelectedRegistryKeysBeforeDeletion,
    TextKey::SettingsChooseAFolderInTheWindowsDialog,
    TextKey::SettingsChooseAFolderToScanForPortable,
    TextKey::SettingsClassicBCURowTinting,
    TextKey::SettingsCleanedLeftoversCanBeRestoredFromUninstall,
    TextKey::SettingsCleanUpRegistryLeftovers,
    TextKey::SettingsCloseSettings,
    TextKey::SettingsCloseSettingsEsc,
    TextKey::SettingsCommaOrSemicolonSeparatedFolderNamesOr,
    TextKey::SettingsCompletionAlerts,
    TextKey::SettingsCurrentUserOnlyNoAdministratorRightsTurns,
    TextKey::SettingsDone,
    TextKey::SettingsExcludeFolders,
    TextKey::SettingsExplorerIntegration,
    TextKey::SettingsExtraFoldersScannedForPortableAppsRemoving,
    TextKey::SettingsFixTheInvalidUninstallHookBeforeClosing,
    TextKey::SettingsFlashesTheRBUTaskbarButtonOnceWhen,
    TextKey::SettingsFlashTaskbarWhenFinished,
    TextKey::SettingsFolderNameOrGamesOld,
    TextKey::SettingsFolderPickerIsOpen,
    TextKey::SettingsFoldersToDescendBelowTheRoot1,
    TextKey::SettingsFourNonMSIUninstallersInParallel,
    TextKey::SettingsGeneral,
    TextKey::SettingsIncludeSubfolders,
    TextKey::SettingsKeepUndoCopiesInQuarantine,
    TextKey::SettingsLeftoverDisposal,
    TextKey::SettingsLeftoversSafety,
    TextKey::SettingsLetsYouRestoreAllFromUninstallHistory,
    TextKey::SettingsMaximumDepth,
    TextKey::SettingsMSIInstallersAlwaysRunOneAtA,
    TextKey::SettingsNewUninstallRunsStartWithThisChoice,
    TextKey::SettingsNewUninstallRunsStartWithThisChoice2,
    TextKey::SettingsNoCustomPortableFoldersYet,
    TextKey::SettingsOneUninstallerAtATime,
    TextKey::SettingsOnlyExactInstallFoldersAndExactUninstall,
    TextKey::SettingsParallelNonMSIUninstallers,
    TextKey::SettingsPerUserOnlyHKCUAddsRBUS,
    TextKey::SettingsPlayCompletionChime,
    TextKey::SettingsPlaysTheWindowsNotificationSoundOnceWhen,
    TextKey::SettingsPortableAppFolders,
    TextKey::SettingsPortableHooks,
    TextKey::SettingsPostUninstallCommand,
    TextKey::SettingsPowershellExeFileAfterPs1,
    TextKey::SettingsPowershellExeFileBeforePs1,
    TextKey::SettingsPreUninstallCommand,
    TextKey::SettingsPrivileges,
    TextKey::SettingsPromptsForWindowsAdministratorApprovalWhenRBU,
    TextKey::SettingsRegistryCleanup,
    TextKey::SettingsRelaunchThisSessionWithAdministratorRightsImmediately,
    TextKey::SettingsRequestAdministratorPrivilegesAutomaticallyOnEveryLaunch,
    TextKey::SettingsRestartAsAdminNow,
    TextKey::SettingsRunsOnlyWhenYouConfigureACommand,
    TextKey::SettingsScanFoldersBelowThisRootAsApp,
    TextKey::SettingsStateBing,
    TextKey::SettingsStateBrave,
    TextKey::SettingsStateCouldNotParseGUISettings,
    TextKey::SettingsStateCouldNotReadGUISettings,
    TextKey::SettingsStateDefaultBrowserAuto,
    TextKey::SettingsStateDuckDuckGo,
    TextKey::SettingsStateGoogle,
    TextKey::SettingsStateGUIStateVersionIsNewerThanSupported,
    TextKey::SettingsText,
    TextKey::SettingsTheStandardAppDataShortcutTaskAndPublisher,
    TextKey::SettingsThreeNonMSIUninstallersInParallel,
    TextKey::SettingsTintWholeRowsByStatusInsteadOf,
    TextKey::SettingsTriggeredOnceWhenANonDryRun,
    TextKey::SettingsTwoNonMSIUninstallersInParallel,
    TextKey::SettingsUninstallExecution,
    TextKey::SettingsUninstallHooks,
    TextKey::SettingsUninstallWithRBUInExplorer,
    TextKey::SettingsWebSearch,
    TextKey::SettingsWebSearchEngine,
    TextKey::SidebarApps,
    TextKey::SidebarAppsMatchTheCurrentSearchAndFilters,
    TextKey::SidebarClearFilters,
    TextKey::SidebarDesktopPackageManagers,
    TextKey::SidebarExcludeEntriesFlaggedAsSystemComponents,
    TextKey::SidebarGROUPBY,
    TextKey::SidebarHideSystem,
    TextKey::SidebarIncludeMicrosoftStoreAppXPackages,
    TextKey::SidebarIncludeOrphanedApps,
    TextKey::SidebarIncludeRemovableWindowsUpdatesUninstallRequiresAdministrator,
    TextKey::SidebarIncludeWindowsOptionalFeaturesUninstallRequiresAdministrator,
    TextKey::SidebarInstalledFilesOrRegistryEntriesWithoutA,
    TextKey::SidebarInvalidSearch,
    TextKey::SidebarInvert,
    TextKey::SidebarIsExcludedClickToIncludeIt,
    TextKey::SidebarMissingOrUnusableUninstallerDanger,
    TextKey::SidebarNoValidSignatureWarning,
    TextKey::SidebarOnly,
    TextKey::SidebarProtectedAppsAreNeverBulkSelectedOr,
    TextKey::SidebarQUICKFILTERS,
    TextKey::SidebarRegisteredAppsWhoseUninstallerExecutableIsMissing,
    TextKey::SidebarResetVisibilityQuickFiltersSourceAndDrive,
    TextKey::SidebarSearchAppsPublishersPaths,
    TextKey::SidebarSearchError,
    TextKey::SidebarShowOnly,
    TextKey::SidebarShowOnlyAppsOn,
    TextKey::SidebarShowOnlyAppsThatDoNotMatch,
    TextKey::SidebarShowOnlyAppsWhoseUninstallerIsUnsigned,
    TextKey::SidebarShowOnlyProtectedApps,
    TextKey::SidebarStoreApps,
    TextKey::SidebarStoreGameLaunchers,
    TextKey::SidebarSystemComponents,
    TextKey::SidebarToggleTheDriveFilter,
    TextKey::SidebarToggleTheSourceFilter,
    TextKey::SidebarValidDigitalSignatureSuccess,
    TextKey::SidebarYourCustomTagsTaggedRightClickAn,
    TextKey::SidebarYOURTAGS,
    TextKey::SortStore,
    TextKey::StartupChrome1MachineWideEntryNeedsAdministrator,
    TextKey::StartupChromeAdjustTheSearchOrClearTheFilter,
    TextKey::StartupChromeClearSearchAndFilters,
    TextKey::StartupChromeMachineWideEntriesNeedAdministrator,
    TextKey::StartupChromeMissingStartupCommand,
    TextKey::StartupChromeNoRunKeysStartupFolderItemsOr,
    TextKey::StartupChromeNoStartupEntriesFound,
    TextKey::StartupChromeNoStartupEntriesMatch,
    TextKey::StartupChromeRelaunchRBUElevatedToReachMachineWide,
    TextKey::StartupChromeReloadingStartupEntries,
    TextKey::StartupChromeReloadStartupEntriesF5,
    TextKey::StartupChromeRemoveEntries,
    TextKey::StartupChromeReviewRemovalOfStartupEntriesWithoutRunning,
    TextKey::StartupChromeReviewUninstalling,
    TextKey::StartupChromeSelectStartupEntriesToRemove,
    TextKey::StartupChromeStartEverySelectedEntryWithWindows,
    TextKey::StartupChromeStartupWarnings,
    TextKey::StartupChromeStopEverySelectedEntryFromStartingWith,
    TextKey::StartupChromeTargetNotFound,
    TextKey::StartupConfirmAfterRemovalRBUScansForUnusedLaunchers,
    TextKey::StartupConfirmAndMore,
    TextKey::StartupConfirmRBUSavesACopyInLOCALAPPDATABu,
    TextKey::StartupConfirmRemove,
    TextKey::StartupConfirmRemoveStartupEntries,
    TextKey::StartupConfirmRemoveStartupEntry,
    TextKey::StartupConfirmThisRemovesTheSelectedEntriesIncludingStartup,
    TextKey::StartupInspectorAfterRemovalReviewTheLauncherFilesFor,
    TextKey::StartupInspectorAnEntryOperationIsRunning,
    TextKey::StartupInspectorCopyTheStartupCommand,
    TextKey::StartupInspectorEntry,
    TextKey::StartupInspectorGoToApp,
    TextKey::StartupInspectorGoToInApplications,
    TextKey::StartupInspectorLocationRegistryKey,
    TextKey::StartupInspectorMachineEveryUser,
    TextKey::StartupInspectorNoInstalledAppCouldBeMatched,
    TextKey::StartupInspectorOpenRegeditAt,
    TextKey::StartupInspectorOpenTheFolderThatHoldsThisCommand,
    TextKey::StartupInspectorOwningApp,
    TextKey::StartupInspectorRemoveStartupEntry,
    TextKey::StartupInspectorRestartRBUAsAdministratorToRemoveMachine,
    TextKey::StartupInspectorReviewRemovingThisEntryWithoutRunningAn,
    TextKey::StartupInspectorStartupCommand,
    TextKey::StartupInspectorUserThisUser,
    TextKey::StartupRestartRBUAsAdministratorToChangeMachine,
    TextKey::StartupSidebarClearFilters,
    TextKey::StartupSidebarDisabled,
    TextKey::StartupSidebarDisabledEntriesCarryNoStatusRail,
    TextKey::StartupSidebarEnabled,
    TextKey::StartupSidebarEnabledEntriesCarryAGreenStatusRail,
    TextKey::StartupSidebarEnabledEntriesWithMissingTargetsCarryAn,
    TextKey::StartupSidebarIsExcludedClickToIncludeIt,
    TextKey::StartupSidebarSearchStartup,
    TextKey::StartupSidebarSearchStartupEntries,
    TextKey::StartupSidebarShowEveryStartupEntryAgain,
    TextKey::StartupSidebarShowOnly,
    TextKey::StartupSidebarShowOnlyCurrentUserEntries,
    TextKey::StartupSidebarShowOnlyEntriesThatAreSwitchedOff,
    TextKey::StartupSidebarShowOnlyEntriesThatStartWithWindows,
    TextKey::StartupSidebarShowOnlyEntriesWithStartupWarnings,
    TextKey::StartupSidebarShowOnlyMachineWideEntries,
    TextKey::StartupSidebarStartupEntriesMatchTheCurrentSearchAnd,
    TextKey::StartupSidebarToggleTheSourceFilter,
    TextKey::StartupSidebarWarning,
    TextKey::StartupSidebarWarnings,
    TextKey::StartupState1MachineWideEntry,
    TextKey::StartupStateClickToOpenInStartupManager,
    TextKey::StartupStateMachine,
    TextKey::StartupStateMachineWideEntries,
    TextKey::StartupStateOff,
    TextKey::StartupStateOn,
    TextKey::StartupStateOpenInStartupManager,
    TextKey::StartupStateRun,
    TextKey::StartupStateRunOnce,
    TextKey::StartupStateScope,
    TextKey::StartupStateSkippedRestartAsAdministratorToChangeThem,
    TextKey::StartupStateSource,
    TextKey::StartupStateTask,
    TextKey::StartupStateText,
    TextKey::StartupStateUser,
    TextKey::StartupStateWarnings,
    TextKey::StartupTableAnEntryOperationIsAlreadyRunning,
    TextKey::StartupTableApp,
    TextKey::StartupTableApplicationWhoseInstallFolderContainsThisCommand,
    TextKey::StartupTableAppliesToEveryUser,
    TextKey::StartupTableAppliesToThisUser,
    TextKey::StartupTableDisableThisStartupEntry,
    TextKey::StartupTableEnableThisStartupEntry,
    TextKey::StartupTableGoToApp,
    TextKey::StartupTableLocationKey,
    TextKey::StartupTableOpenFileLocation,
    TextKey::StartupTableOwnedBy,
    TextKey::StartupTableReloadList,
    TextKey::StartupTableRemoveStartupEntry,
    TextKey::StartupTableSelectAllShownStartupEntries,
    TextKey::StartupTableSelectStartupEntry,
    TextKey::StartupTableSortBy,
    TextKey::StartupTableStartupSource,
    TextKey::StartupTableUninstall,
    TextKey::StartupUninstall,
    TextKey::TableHeaderSelectAllShownApplications,
    TextKey::TableHeaderSortByDragToReorder,
    TextKey::TableHeaderSortByPrivateDiskUseIncludingMatched,
    TextKey::TableMenuAppID,
    TextKey::TableMenuClearTag,
    TextKey::TableMenuColumns,
    TextKey::TableMenuCopySummary,
    TextKey::TableMenuCopyTheLowerCaseSHA256Of,
    TextKey::TableMenuExcludeTheAppFromBulkUninstallsAnd,
    TextKey::TableMenuHideSelectedApps,
    TextKey::TableMenuIncludeTheAppInBulkUninstallsAgain,
    TextKey::TableMenuInstallLocation,
    TextKey::TableMenuInstallLocation2,
    TextKey::TableMenuNamePublisherVersionSourceLocationUninstall,
    TextKey::TableMenuOpenInstallLocation,
    TextKey::TableMenuRegistryKey,
    TextKey::TableMenuRemoveDeadRegistryEntries,
    TextKey::TableMenuRemoveDeadRegistryEntry,
    TextKey::TableMenuResetColumns,
    TextKey::TableMenuSelectOneOrMoreAppsFirst,
    TextKey::TableMenuShowDetails,
    TextKey::TableMenuTag,
    TextKey::TableMenuUnhideSelectedApps,
    TextKey::TableMenuUninstallCommand,
    TextKey::TableMenuUninstallerSHA256,
    TextKey::TableMenuVerifyingSignature,
    TextKey::TableMenuWriteTheSelectedAppsAsAppIDs,
    TextKey::TableRowsASilentUninstallCommandIsKnown,
    TextKey::TableRowsASilentUninstallCommandMayWork,
    TextKey::TableRowsChecking,
    TextKey::TableRowsEstimatedFromTheLastChangeToThe,
    TextKey::TableRowsEstimatedFromWhenSteamCreatedTheLocal,
    TextKey::TableRowsEstimatedFromWhenThePackageFolderWas,
    TextKey::TableRowsEstimatedInstalledSizeUpdatesCachesAndShared,
    TextKey::TableRowsMaybe,
    TextKey::TableRowsNoRegisteredInstallLocation,
    TextKey::TableRowsNoSizeReported,
    TextKey::TableRowsNote,
    TextKey::TableRowsNotLinkedToAnyStartupEntry,
    TextKey::TableRowsPartialMeasurement,
    TextKey::TableRowsPrivateSpaceOnDisk,
    TextKey::TableRowsProgramAndOtherFiles,
    TextKey::TableRowsProtectedFromBulkUninstall,
    TextKey::TableRowsSelectApplication,
    TextKey::TableRowsSharedExcluded,
    TextKey::TableRowsStoreApp,
    TextKey::TableRowsSystemComponent,
    TextKey::TableRowsText,
    TextKey::TableRowsText2,
    TextKey::TableRowsTheReportedEstimateIsLargerThanThe,
    TextKey::TableRowsTheUninstallerRequiresInteraction,
    TextKey::TableRowsTodayAndThePrevious7Days,
    TextKey::TableRowsUninstallingMayLeaveDataBehindSeeApp,
    TextKey::TableRowsVerified,
    TextKey::TableRowsVerifyingTheAuthenticodeSignatureOfTheUninstaller,
    TextKey::TableRowsWindowsReportsWhenThisPackageWasInstalled,
    TextKey::TargetPickerDropALnkShortcutOrAppFolder,
    TextKey::TargetPickerMoveOverAWindowAndPressSpace,
    TextKey::ToolbarClearSearch,
    TextKey::ToolbarCtrlF,
    TextKey::ToolbarDragOntoAnyOpenWindowToFind,
    TextKey::ToolbarExport,
    TextKey::ToolbarExportTheSelectedAppsAsAppIDs,
    TextKey::ToolbarForce,
    TextKey::ToolbarForceUninstallIsUnavailableForStoreGame,
    TextKey::ToolbarHideSidebar,
    TextKey::ToolbarMoveOverAWindowAndPressSpace,
    TextKey::ToolbarOpenTheUninstallWizardWithQuietMode,
    TextKey::ToolbarRescanInstalledAppsF5,
    TextKey::ToolbarReviewAndUninstallTheSelectedApps,
    TextKey::ToolbarScanning,
    TextKey::ToolbarSearchApps,
    TextKey::ToolbarSearchAppsPublishers,
    TextKey::ToolbarSelected,
    TextKey::ToolbarSelected2,
    TextKey::ToolbarSelectedAppsOnDiskShowSelectedApps,
    TextKey::ToolbarShowSidebar,
    TextKey::ToolbarSkipTheVendorUninstallerAndRemoveEntire,
    TextKey::ToolbarTarget,
    TextKey::ToolbarTargetArmed,
    TextKey::ToolbarTargetWindow,
    TextKey::ToolbarTargetWindowArmed,
    TextKey::ToolbarText,
    TextKey::ToolbarUninstall,
    TextKey::ToolbarWaitForTheScanToFinish,
    TextKey::ProgramFilesPersonalFiles,
    TextKey::ProgramFilesPersonalFolder,
    TextKey::ProgramFilesPersonalFolders,
    TextKey::ToolsCleanUpProgramFilesFolders,
    TextKey::ToolsCleanUpProgramFilesFolders2,
    TextKey::ToolsCloseTheUninstallWizardFirst,
    TextKey::ToolsConfirmDelete,
    TextKey::ToolsContainsBinariesOutsideAnAppInstallNot,
    TextKey::ToolsCreate,
    TextKey::ToolsCreateANewRestorePoint,
    TextKey::ToolsCreatingARestorePointRequiresAdministratorPrivileges,
    TextKey::ToolsCreatingRestorePoint,
    TextKey::ToolsDeletedPermanently,
    TextKey::ToolsDeleteSelected,
    TextKey::ToolsDescription,
    TextKey::ToolsEmptyUnclaimed,
    TextKey::ToolsFindFilesRegistryEntriesAndEmptyTask,
    TextKey::ToolsFindLeftovers,
    TextKey::ToolsLoadPreset,
    TextKey::ToolsMovedToTheRecycleBin,
    TextKey::ToolsNoInstalledAppClaimsThisFolder,
    TextKey::ToolsNoInstalledApplicationClaimsThisFolder,
    TextKey::ToolsNoLooseProgramFilesFoldersFound,
    TextKey::ToolsRemovedFolderS,
    TextKey::ToolsRemovedFolderSCouldNotBeRemoved,
    TextKey::ToolsRemovingFoldersUnderProgramFilesRequiresAdministrator,
    TextKey::ToolsReviewMatchedAndMissingAppsBeforeApplying,
    TextKey::ToolsSavePreset,
    TextKey::ToolsSaveTheCurrentSelectionFilteredAppsAs,
    TextKey::ToolsScanningProgramFiles,
    TextKey::ToolsSelected,
    TextKey::ToolsSelectOneOrMoreAppsInThe,
    TextKey::ToolsStartDiskCleanup,
    TextKey::ToolsStateRestorePointCreatedSuccessfully,
    TextKey::ToolsText,
    TextKey::ToolsTheAppScanIsStillStarting,
    TextKey::ToolsTheFolderIsEmptyAndCanBe,
    TextKey::ToolsTools,
    TextKey::ToolsUnclaimedLeftover,
    TextKey::ToolsUninstallHistory,
    TextKey::ToolsUnknownError,
    TextKey::ToolsWaitForScanningToFinishAndClose,
    TextKey::ToolsWaitForTheAppScanToFinish,
    TextKey::TopBarApplications,
    TextKey::TopBarAppsYouHidFromTheMainList,
    TextKey::TopBarElevate,
    TextKey::TopBarFinishTheCurrentUninstallFirst,
    TextKey::TopBarHidden,
    TextKey::TopBarHidden2,
    TextKey::TopBarManageInstalledApplications,
    TextKey::TopBarManageStartupEntries,
    TextKey::TopBarRustBulkUninstaller,
    TextKey::TopBarTheme,
    TextKey::TopBarUpdate,
    TextKey::TopBarUpdateAvailableVVOpensTheUpdate,
    TextKey::TopBarUpdateV,
    TextKey::TopBarWaitForTheCurrentUninstallRunTo,
    TextKey::TreemapAcrossApps,
    TextKey::TreemapApps,
    TextKey::TreemapAreasScaledForReadabilitySizesAndAre,
    TextKey::TreemapBalanced,
    TextKey::TreemapClickToInspectCtrlClickSelects,
    TextKey::TreemapCollapseDiskFootprint,
    TextKey::TreemapCompressTileAreasSoSmallInstallsStay,
    TextKey::TreemapDiskFootprint,
    TextKey::TreemapEaGames,
    TextKey::TreemapEpicGames,
    TextKey::TreemapExcludeGameInstallsFromTheFootprintThe,
    TextKey::TreemapExpandDiskFootprint,
    TextKey::TreemapFilteredFootprint,
    TextKey::TreemapGamesHidden,
    TextKey::TreemapGogGalaxyGames,
    TextKey::TreemapHideGames,
    TextKey::TreemapIotGames,
    TextKey::TreemapLinear,
    TextKey::TreemapOfShownFootprint,
    TextKey::TreemapOriginGames,
    TextKey::TreemapOther,
    TextKey::TreemapSteamApp,
    TextKey::TreemapText,
    TextKey::TreemapTileAreaIsProportionalToBytes,
    TextKey::TreemapUbisoftGameLauncherGames,
    TextKey::UpdateDetectedInstallType,
    TextKey::UpdateDownloading,
    TextKey::UpdateDownloadInstall,
    TextKey::UpdateDownloadRestart,
    TextKey::UpdateLater,
    TextKey::UpdateVerified,
    TextKey::UpdateMissingCli,
    TextKey::UpdateUnauthenticated,
    TextKey::UpdateAuthCheckFailed,
    TextKey::UpdateProceed,
    TextKey::UpdateLaunchingUpdater,
    TextKey::UpdateMB,
    TextKey::UpdateNoReleaseNotesWereProvidedForThis,
    TextKey::UpdateOpenOnGitHub,
    TextKey::UpdateReleaseNotes,
    TextKey::UpdateUpdateAvailable,
    TextKey::UpdateVerifyingSHA256,
    TextKey::UpdateVV,
    TextKey::ViewModelAppX,
    TextKey::ViewModelBurn,
    TextKey::ViewModelForceUninstallIsUnavailable,
    TextKey::ViewModelGameLauncherManagedAppsNeedTheirLauncher,
    TextKey::ViewModelInnoSetup,
    TextKey::ViewModelInstallShield,
    TextKey::ViewModelInvalidSignature,
    TextKey::ViewModelMaybeQuiet,
    TextKey::ViewModelMSIInstallsNeedTheNativeWindowsInstaller,
    TextKey::ViewModelNeutral,
    TextKey::ViewModelNoInstallLocationIsKnown,
    TextKey::ViewModelPortable,
    TextKey::ViewModelProtectedAppsCannotBeForceUninstalled,
    TextKey::ViewModelSharedOrSystemInstallRootsCannotBe,
    TextKey::ViewModelSignedOfflineRevocationNotChecked,
    TextKey::ViewModelSignedRevocationChecked,
    TextKey::ViewModelSquirrel,
    TextKey::ViewModelStoreAppXAppsNeedTheNativeUninstaller,
    TextKey::ViewModelSystemComponentsAreBlocked,
    TextKey::ViewModelWindowsFeaturesAndUpdatesAreManagedBy,
    TextKey::Views1App,
    TextKey::ViewsAdjustTheFiltersOrClearTheSearch,
    TextKey::ViewsApps,
    TextKey::ViewsBackToApplications,
    TextKey::ViewsCheckingSignaturesAndFolderSizesInThe,
    TextKey::ViewsHiddenApps,
    TextKey::ViewsHistoryRecovered,
    TextKey::ViewsHistoryRecoveryExplanation,
    TextKey::ViewsHistoryRecoveryFailed,
    TextKey::ViewsHistoryRecoveryTitle,
    TextKey::ViewsLoadingWindowsFeatures,
    TextKey::ViewsLoadingWindowsFeaturesAndUpdates,
    TextKey::ViewsLoadingWindowsUpdates,
    TextKey::ViewsNoApplicationsFound,
    TextKey::ViewsNoAppsMatchTheseFilters,
    TextKey::ViewsNoAppsTaggedAsYet,
    TextKey::ViewsNoHiddenApps,
    TextKey::ViewsResetFilters,
    TextKey::ViewsReturnEveryHiddenAppToApplications,
    TextKey::ViewsReturnTheSelectedAppsToApplications,
    TextKey::ViewsRightClickAnyApplicationOrUseThe,
    TextKey::ViewsRightClickAnyAppOrOpenThe,
    TextKey::ViewsScanningInstalledApplications,
    TextKey::ViewsRestoreHistory,
    TextKey::ViewsRestoreSettings,
    TextKey::ViewsSettingsRecovered,
    TextKey::ViewsSettingsRecoveryExplanation,
    TextKey::ViewsSettingsRecoveryFailed,
    TextKey::ViewsSettingsRecoveryTitle,
    TextKey::ViewsStartingEngine,
    TextKey::ViewsTargetWindowArmedMoveOverAWindow,
    TextKey::ViewsTheScanDidNotReturnAnyInstalled,
    TextKey::ViewsUnhideAll,
    TextKey::ViewsUnhideSelected,
    TextKey::ViewsUnhideSelected2,
    TextKey::ViewsWaitForTheScanToFinishBefore,
    TextKey::ViewsWarnings,
    TextKey::WindowCloseWindow,
    TextKey::WindowMaximizeWindow,
    TextKey::WindowMinimizeWindow,
    TextKey::WindowRestoreWindow,
    TextKey::WizardBulkUninstall,
    TextKey::WizardBulkUninstallFinished,
    TextKey::WizardComplete,
    TextKey::WizardConsentConsentIsAboutToTimeOut,
    TextKey::WizardConsentConsentTimesOutInSeconds,
    TextKey::WizardConsentEndProcessesAndContinue,
    TextKey::WizardConsentPid,
    TextKey::WizardConsentProcessesAreLockingFiles,
    TextKey::WizardConsentRequestPending,
    TextKey::WizardConsentSkipApp,
    TextKey::WizardConsentTheUninstallerForIsWaitingForProcess,
    TextKey::WizardDoneCleanupAbortedBeforeDeletingCandidatesCheckThe,
    TextKey::WizardDoneCleanupReport,
    TextKey::WizardDoneCloseTheProgramsUsingTheseFilesThen,
    TextKey::WizardDoneItemsKeptByChoiceEachResultRepresents,
    TextKey::WizardDoneLockedFilesCanStillBeRemoved,
    TextKey::WizardDoneLockedItemSWillBeRemovedOn,
    TextKey::WizardDoneLockedLeftoverSWereSkippedBecauseA,
    TextKey::WizardDoneRegistryBackup,
    TextKey::WizardDoneRequiresAdministratorPrivilegesRestartRBUAsAdministrator,
    TextKey::WizardDoneScheduleLockedFileSForDeletionOn,
    TextKey::WizardDoneSchedulingDeletionOnReboot,
    TextKey::WizardDoneSkipped,
    TextKey::WizardDoneTheQueueWasAborted,
    TextKey::WizardDoneUndoAvailableInUninstallHistory,
    TextKey::WizardDoneUninstallSummary,
    TextKey::WizardFilesAndWindowsRegistrations,
    TextKey::WizardLeftoverContentsContents,
    TextKey::WizardLeftoverContentsContentsOf,
    TextKey::WizardLeftoverContentsFile,
    TextKey::WizardLeftoverContentsNoEntriesShownInThisPreview,
    TextKey::WizardLeftoverContentsSelect,
    TextKey::WizardLeftoverContentsShowingOfItemsIncludingTheParentFolder,
    TextKey::WizardLeftoverContentsType,
    TextKey::WizardLeftoversAdministratorRequired,
    TextKey::WizardLeftoversAllAvailableItemsAreSelected,
    TextKey::WizardLeftoversAllRemainingCandidatesAreBlockedRBUCannot,
    TextKey::WizardLeftoversAppName,
    TextKey::WizardLeftoversBackupsSelectSeparately,
    TextKey::WizardLeftoversBlocked,
    TextKey::WizardLeftoversCheckFirst,
    TextKey::WizardLeftoversCheckingFilesFoldersShortcutsAndRegistryEntries,
    TextKey::WizardLeftoversCheckingFoldersAndRegistrations,
    TextKey::WizardLeftoversCheckingLaunchersAppDataAndRegistrations,
    TextKey::WizardLeftoversClean,
    TextKey::WizardLeftoversCleaningSelectedLeftovers,
    TextKey::WizardLeftoversCleanupIsInProgress,
    TextKey::WizardLeftoversCollapseAll,
    TextKey::WizardLeftoversDetails,
    TextKey::WizardLeftoversDisableTask,
    TextKey::WizardLeftoversDisableThisTaskWithoutDeletingIt,
    TextKey::WizardLeftoversDisabling,
    TextKey::WizardLeftoversElevatedCleanupUsesAdministratorRecovery,
    TextKey::WizardLeftoversEnterTheNameOfAnAppYou,
    TextKey::WizardLeftoversExpandAll,
    TextKey::WizardLeftoversExtraReviewLocked,
    TextKey::WizardLeftoversExtraReviewUnlocked,
    TextKey::WizardLeftoversForceUninstallRunTheVendorUninstallerWas,
    TextKey::WizardLeftoversIfASelectedLeftoverIsLockedBy,
    TextKey::WizardLeftoversIncludesAppDataBackupsAndPublicLaunchers,
    TextKey::WizardLeftoversInScannedFoldersLogicalSize,
    TextKey::WizardLeftoversItem,
    TextKey::WizardLeftoversJumpToThisServiceSRegistryKey,
    TextKey::WizardLeftoversKept,
    TextKey::WizardLeftoversLikelyLeftovers,
    TextKey::WizardLeftoversLockingClearsRiskySelectionsBackupsAndPublic,
    TextKey::WizardLeftoversLockRiskyItems,
    TextKey::WizardLeftoversLogicalFileSizesCanExceedSpaceFreed,
    TextKey::WizardLeftoversLogicalSizeSelected,
    TextKey::WizardLeftoversManualReview,
    TextKey::WizardLeftoversNameMatchesCanBelongToOtherApps,
    TextKey::WizardLeftoversNewSearch,
    TextKey::WizardLeftoversNoAppsUninstalledSuccessfullySoLeftoversWere,
    TextKey::WizardLeftoversNoItemsAreAvailableForSelection,
    TextKey::WizardLeftoversNoLeftoverCandidatesFoundForTheApps,
    TextKey::WizardLeftoversNoMatchingFilesFoldersOrRegistryEntries,
    TextKey::WizardLeftoversNoMatchingLeftoversFoundInTheLocations,
    TextKey::WizardLeftoversNoOtherLeftoversFound,
    TextKey::WizardLeftoversOfSelected,
    TextKey::WizardLeftoversOnlyAvailableDuringLeftoverReviewAfterAn,
    TextKey::WizardLeftoversOnlyAvailableForCompleteSelectionsAfterUninstall,
    TextKey::WizardLeftoversOnlyBlockedOrManualReviewCandidatesRemain,
    TextKey::WizardLeftoversOpenServices,
    TextKey::WizardLeftoversOpenTheWindowsServicesConsole,
    TextKey::WizardLeftoversPermanentlyDeleteThisStartupFileOrShortcut,
    TextKey::WizardLeftoversPermanentlyRemoveThisStartupRegistration,
    TextKey::WizardLeftoversPublicLaunchersSelectSeparately,
    TextKey::WizardLeftoversRBUChecksAppDataBackupsLaunchersRegistry,
    TextKey::WizardLeftoversRBUSavesACopyInLOCALAPPDATABu,
    TextKey::WizardLeftoversRBUSavesARegBackupBeforeRemoving,
    TextKey::WizardLeftoversRefreshLeftoversAndClearSelectionsTheUninstaller,
    TextKey::WizardLeftoversRegistryCleanupIsOffRBUWillKeep,
    TextKey::WizardLeftoversRegistryCleanupOff,
    TextKey::WizardLeftoversRegistryCleanupWasTurnedOffInOptions,
    TextKey::WizardLeftoversRemoveAndScan,
    TextKey::WizardLeftoversRemoveEntry,
    TextKey::WizardLeftoversRemovingStartupEntry,
    TextKey::WizardLeftoversRequiresAdministratorPrivileges,
    TextKey::WizardLeftoversRestartRBUAsAdministratorToDisableA,
    TextKey::WizardLeftoversReviewAppData,
    TextKey::WizardLeftoversReviewTheSelectedItemsBeforeCleanup,
    TextKey::WizardLeftoversRiskyItemLockedUseUnlockRiskyItems,
    TextKey::WizardLeftoversRiskyItemsAreUnlockedReviewEachReason,
    TextKey::WizardLeftoversScanAgain,
    TextKey::WizardLeftoversScanFailed,
    TextKey::WizardLeftoversScheduleLockedItemsForDeletionOnReboot,
    TextKey::WizardLeftoversSelectAll,
    TextKey::WizardLeftoversSelectingAFolderIncludesEverythingInsideIt,
    TextKey::WizardLeftoversSelectLikely,
    TextKey::WizardLeftoversSelectOnlyLikelyLeftoversThisClearsAll,
    TextKey::WizardLeftoversSizeNotMeasured,
    TextKey::WizardLeftoversSomeLeftoverLocationsCouldNotBeScanned,
    TextKey::WizardLeftoversSomeMachineWideLocationsRequireAdministratorPrivileges,
    TextKey::WizardLeftoversText,
    TextKey::WizardLeftoversText2,
    TextKey::WizardLeftoversText3,
    TextKey::WizardLeftoversText4,
    TextKey::WizardLeftoversTheScannerIsUnavailable,
    TextKey::WizardLeftoversTheseEntriesStillPointToAMissing,
    TextKey::WizardLeftoversTheStartupManagerIsUnavailable,
    TextKey::WizardLeftoversTheTaskDefinitionFileIsUnavailable,
    TextKey::WizardLeftoversTheTaskSScopeCouldNotBe,
    TextKey::WizardLeftoversThisCandidateHasNoRegistryKey,
    TextKey::WizardLeftoversThisCandidateIsHandledByItsManual,
    TextKey::WizardLeftoversTopLevelFoldersRegistryEntriesOtherItems,
    TextKey::WizardLeftoversUnavailable,
    TextKey::WizardLeftoversUninstallSFailedLeftoversOnlyCoverApps,
    TextKey::WizardLeftoversUnlockRiskyItems,
    TextKey::WizardLeftoversWindowsRegistrations,
    TextKey::WizardOptions,
    TextKey::WizardOptionsAllowTheseCustomCommandsForThisRun,
    TextKey::WizardOptionsAppsHaveNoQuietCommandAndMay,
    TextKey::WizardOptionsAppSRunWithCustomQuietFlags,
    TextKey::WizardOptionsBackupsMandatory,
    TextKey::WizardOptionsConfirmForceUninstallOnTheReviewStep,
    TextKey::WizardOptionsCustomCommands,
    TextKey::WizardOptionsForceMode,
    TextKey::WizardOptionsForceUninstallAlwaysBacksUpRegistryLeftovers,
    TextKey::WizardOptionsIfABackupFailsRBUStopsThe,
    TextKey::WizardOptionsLockingProcessesStayOpenEntireReviewedFolders,
    TextKey::WizardOptionsManagedByWindowsOrNoNativeCommand,
    TextKey::WizardOptionsNativeUninstallerSkippedQuietOptionsDoNot,
    TextKey::WizardOptionsOneAppHasNoQuietCommandAnd,
    TextKey::WizardOptionsRBUBacksUpEachSelectedKeyTo,
    TextKey::WizardOptionsRegistryLeftoversAreBackedUpAsReg,
    TextKey::WizardOptionsRequiresAdministratorRightsIfTheRestorePoint,
    TextKey::WizardOptionsRestorePointCreationNeedsElevationFailureAborts,
    TextKey::WizardOptionsSafetyAndCleanup,
    TextKey::WizardOptionsStandardUser,
    TextKey::WizardOptionsStartUninstall,
    TextKey::WizardOptionsTurnThisOffToConfirmBeforeRBU,
    TextKey::WizardOptionsUninstallBehavior,
    TextKey::WizardOptionsUseASilentCommandWhenAvailableOtherwise,
    TextKey::WizardOptionsUseSilentUninstallCommandsWhenAvailableOtherwise,
    TextKey::WizardOptionsVendorUninstallersAreSkippedForThisRun,
    TextKey::WizardOptionsWhenOffEachLockedAppAsksFor,
    TextKey::WizardProgress,
    TextKey::WizardRemoveDeadRegistryEntries,
    TextKey::WizardReview,
    TextKey::WizardReviewAfterUninstallReviewLeftoverFilesAndFolders,
    TextKey::WizardReviewAfterUninstallReviewLeftoverFilesFoldersAnd,
    TextKey::WizardReviewAndMore,
    TextKey::WizardReviewCheckFoldersAgain,
    TextKey::WizardReviewCheckingFolderContentsAndInstalledApps,
    TextKey::WizardReviewConfirmThatYouUnderstandForceUninstallSkips,
    TextKey::WizardReviewEntireFolder,
    TextKey::WizardReviewExcludeThisAppFromThisRunIt,
    TextKey::WizardReviewForceUninstallSkipsTheVendorUninstallerEntire,
    TextKey::WizardReviewIAgreeToRemoveTheEntireFolders,
    TextKey::WizardReviewInstallerIsKnownToBeInteractive,
    TextKey::WizardReviewLocalUninstaller,
    TextKey::WizardReviewNoAppsLeftInThisListCancel,
    TextKey::WizardReviewNoUninstallCommandThisAppWillFail,
    TextKey::WizardReviewRemoveDeadEntriesInstead,
    TextKey::WizardReviewRemoveFromList,
    TextKey::WizardReviewRequiredBeforeAForceUninstallRunCan,
    TextKey::WizardReviewSelectedApp,
    TextKey::WizardReviewSelectedApps,
    TextKey::WizardReviewSkippedAppSThatForceUninstallCannot,
    TextKey::WizardReviewSkippedProtectedAppSUnprotectAnApp,
    TextKey::WizardReviewSomeSelectedAppsHaveNoUninstallerExecutable,
    TextKey::WizardReviewSteamAppsMustBeUninstalledThroughSteam,
    TextKey::WizardReviewSystemComponentSelected,
    TextKey::WizardReviewUninstallHandsOffToAnExternalLauncher,
    TextKey::WizardRunningAbort,
    TextKey::WizardRunningConfirmAbort,
    TextKey::WizardRunningCopied,
    TextKey::WizardRunningCopyLog,
    TextKey::WizardRunningCopyTheFullUninstallLogToThe,
    TextKey::WizardRunningElapsed,
    TextKey::WizardRunningEndProcess,
    TextKey::WizardRunningEndProcessFor,
    TextKey::WizardRunningFailed,
    TextKey::WizardRunningFinishingUninstall,
    TextKey::WizardRunningInterruptThisUninstallerAndContinueWithThe,
    TextKey::WizardRunningKeepRunning,
    TextKey::WizardRunningKeepWaiting,
    TextKey::WizardRunningLatestMessagesCopyLogIncludesEarlierMessages,
    TextKey::WizardRunningLiveLog,
    TextKey::WizardRunningNoApplicationsWereUninstalledLeftoversWereNot,
    TextKey::WizardRunningOfAppsFinished,
    TextKey::WizardRunningPreparingUninstall,
    TextKey::WizardRunningReEnqueueThisFailedAppBoundedManual,
    TextKey::WizardRunningResults,
    TextKey::WizardRunningRetry,
    TextKey::WizardRunningRetryWait,
    TextKey::WizardRunningReviewLeftovers,
    TextKey::WizardRunningSkipCurrent,
    TextKey::WizardRunningStoppingCanLeavePartialInstallations,
    TextKey::WizardRunningStoppingTheUninstallerCanLeaveAPartial,
    TextKey::WizardRunningStopRequestedWaitingForTheUninstallerTo,
    TextKey::WizardRunningStopTheCurrentOperationAndCancelRemaining,
    TextKey::WizardRunningStopUninstaller,
    TextKey::WizardRunningUninstallSFailedLeftoversWereOnlyScanned,
    TextKey::WizardRunningUninstallSWereSkipped,
    TextKey::WizardRunningUninstallSWereSkippedNoApplicationsWere,
    TextKey::WizardRunningUseOnlyIfTheUninstallerIsStuck,
    TextKey::WizardRunningWaitingForWindowsInstallerToFinishThis,
    TextKey::WizardRunningWakeTheAutomaticRetryWaitImmediately,
    TextKey::WizardRunningWindowsInstallerMayContinueInTheBackground,
    TextKey::WizardSelectedAppSArePerMachineInstalls,
    TextKey::WizardStartupLeftovers,
    TextKey::WizardStateCleanup,
    TextKey::WizardStateCreatingRestorePoint,
    TextKey::WizardStateDryRunStartedForAppS,
    TextKey::WizardStateEndingLockingProcessEsFor,
    TextKey::WizardStateFinishedSucceededRebootRequiredFailedSkipped,
    TextKey::WizardStateForceScanningLeftoversForAppS,
    TextKey::WizardStateForceUninstallNativeUninstallerSkipped,
    TextKey::WizardStateLeftoverCleanup,
    TextKey::WizardStateLeftoverSScheduledForDeletionOnReboot,
    TextKey::WizardStateMatchedTheRemovedApplication,
    TextKey::WizardStatePreUninstallHookFailedFor,
    TextKey::WizardStateQueueStartedWithAppS,
    TextKey::WizardStateRestorePointCreated,
    TextKey::WizardStateRestorePointFailed,
    TextKey::WizardStateRetryInMsAfterExit,
    TextKey::WizardStateStartingAttempt,
    TextKey::WizardStateStartingForceUninstallRunSNativeUninstaller,
    TextKey::WizardStateStartingUninstallS,
    TextKey::WizardStateStartupCleanup,
    TextKey::WizardStateText,
    TextKey::WizardStepOf4,
    TextKey::WizardText,
    TextKey::WizardText2,
    TextKey::WizardUninstallApp,
    TextKey::WizardUseInteractiveMode,
    TextKey::ExitCloseRbu,
    TextKey::ExitWaitForTheCurrentOperationToFinishAndSave,
    TextKey::ExitStayInRbu,
    TextKey::ExitFinishAndClose,
    TextKey::ExitAbortingMayLeavePartialInstallations,
    TextKey::ExitAbortQueueAndClose,
    TextKey::CommonCancellingScan,
    TextKey::ActionsTheWorkerIsNotRunning,
    TextKey::CommonLoadingLabel,
    TextKey::SettingsLanguage,
    TextKey::SidebarVisibility,
    TextKey::SidebarSources,
    TextKey::SidebarDrives,
    TextKey::StartupSidebarStatus,
    TextKey::StartupSidebarScope,
    TextKey::HistoryRestoreUnverifiedReg,
    TextKey::HistoryRestoreReg,
    TextKey::PresetsBulkCrapUninstallerListMatchedUnmatched,
    TextKey::PresetsReferencesMatchedAmbiguous,
    TextKey::PresetsReferencesMatched,
    TextKey::UpdateProgress,
    TextKey::NounApp,
    TextKey::NounApps,
    TextKey::NounFile,
    TextKey::NounFiles,
    TextKey::NounFolder,
    TextKey::NounFolders,
    TextKey::NounItem,
    TextKey::NounItems,
    TextKey::ToolsEmptyFoldersDescription,
    TextKey::ToolsRestorePointSystemProtectionNote,
    TextKey::WizardStepReview,
    TextKey::WizardStepOptions,
    TextKey::WizardStepProgress,
    TextKey::WizardStepLeftovers,
    TextKey::JunkKindInstallDirectory,
    TextKey::JunkKindPublisherFolder,
    TextKey::JunkKindApplicationData,
    TextKey::JunkKindStartMenuShortcut,
    TextKey::JunkKindDesktopShortcut,
    TextKey::JunkKindUninstallRegistryKey,
    TextKey::JunkKindApplicationRegistryKey,
    TextKey::JunkKindEmptyRegistryKey,
    TextKey::JunkKindStaleRegistryValue,
    TextKey::JunkKindEmptyTaskSchedulerFolder,
    TextKey::JunkKindScheduledTask,
    TextKey::JunkKindWindowsService,
    TextKey::JunkKindCommonFilesFolder,
    TextKey::JunkKindStartMenuFolder,
    TextKey::JunkKindDesktopFolder,
    TextKey::JunkKindQuickLaunchFolder,
    TextKey::JunkKindSendToFolder,
    TextKey::JunkKindQuickLaunchShortcut,
    TextKey::JunkKindSendToShortcut,
    TextKey::JunkKindSavedGameData,
    TextKey::ScanWarningRequiresAdministrator,
    TextKey::ScanWarningAccessDenied,
    TextKey::ScanWarningIoError,
    TextKey::ScanWarningTimeout,
    TextKey::ScanWarningRedirectedFolderSkipped,
    TextKey::ScanWarningChangedDuringScan,
    TextKey::ScanWarningScanFailed,
    TextKey::WizardLeftoversReasonFolderNameMatchesRemovedApplication,
    TextKey::WizardLeftoversReasonProtectedSharedRegistration,
];

mod ar;
mod en;
mod es;
mod fr;
mod hi;
mod id;
mod pt;
mod ru;
mod tr;
mod uk;
mod zh_cn;

/// Raw catalog text without Arabic display compensation.
fn raw_catalog(lang: UiLanguage, key: TextKey) -> &'static str {
    match lang {
        UiLanguage::En => en::s(key),
        UiLanguage::ZhCn => zh_cn::s(key),
        UiLanguage::Tr => tr::s(key),
        UiLanguage::Uk => uk::s(key),
        UiLanguage::Hi => hi::s(key),
        UiLanguage::Es => es::s(key),
        UiLanguage::Ar => ar::s(key),
        UiLanguage::Fr => fr::s(key),
        UiLanguage::Pt => pt::s(key),
        UiLanguage::Id => id::s(key),
        UiLanguage::Ru => ru::s(key),
    }
}

fn is_arabic_char(c: char) -> bool {
    matches!(
        c as u32,
        0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x0870..=0x089F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF
    )
}

fn is_ltr_strong(c: char) -> bool {
    c.is_ascii_alphanumeric() || (c.is_alphabetic() && !is_arabic_char(c))
}

fn first_alphabetic_is_arabic(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(is_arabic_char)
}

fn is_bracket(c: char) -> bool {
    matches!(c, '(' | ')' | '[' | ']')
}

fn mirror_bracket(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        other => other,
    }
}

fn matching_bracket(chars: &[char], open: usize) -> Option<usize> {
    let (open_char, close_char) = match chars[open] {
        '(' => ('(', ')'),
        '[' => ('[', ']'),
        _ => return None,
    };
    let mut depth = 0usize;
    for (index, &ch) in chars.iter().enumerate().skip(open) {
        if ch == open_char {
            depth += 1;
        } else if ch == close_char {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

/// Arabic letter mark (U+061C) used to force RTL shaping of a paragraph.
const ARABIC_LETTER_MARK: char = '\u{061C}';
/// Left-to-right isolate (U+2066): an atomic LTR token inside RTL text.
const LEFT_TO_RIGHT_ISOLATE: char = '\u{2066}';
/// First-strong isolate (U+2068): direction taken from the isolated content.
const FIRST_STRONG_ISOLATE: char = '\u{2068}';
/// Pop directional isolate (U+2069).
const POP_DIRECTIONAL_ISOLATE: char = '\u{2069}';

fn is_isolate_start(c: char) -> bool {
    c == LEFT_TO_RIGHT_ISOLATE || c == FIRST_STRONG_ISOLATE
}

/// Returns the index of the PDI matching the isolate opened at `open`.
fn isolate_end(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, &ch) in chars.iter().enumerate().skip(open) {
        if is_isolate_start(ch) {
            depth += 1;
        } else if ch == POP_DIRECTIONAL_ISOLATE {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

/// Whether an LTR unit (`(…)`, `[…]`, or an isolate) follows at `index`.
/// Sentence punctuation before such a unit stays inside the LTR sentence.
fn follows_ltr_unit(chars: &[char], index: usize) -> bool {
    match chars.get(index) {
        Some(&ch) if is_isolate_start(ch) => isolate_end(chars, index)
            .is_some_and(|close| !chars[index + 1..close].iter().any(|&ch| is_arabic_char(ch))),
        Some(&ch) if ch == '(' || ch == '[' => {
            matching_bracket(chars, index).is_some_and(|close| {
                let group = &chars[index..=close];
                !group.iter().any(|&ch| is_arabic_char(ch))
                    && group.iter().any(|&ch| is_ltr_strong(ch))
            })
        }
        _ => false,
    }
}

fn is_sentence_punctuation(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?')
}

/// Pre-reverses embedded LTR units of one line. Bracketed units are reversed
/// and their brackets swapped so the shaper's own RTL mirroring restores
/// `(…)` / `[…]` instead of flipping them twice. Explicit LRI/FSI isolates are
/// atomic, so shortcuts and counts never merge across a neutral separator.
fn arabic_segment(segment: &str) -> String {
    let chars: Vec<char> = segment.chars().collect();
    let mut out = String::with_capacity(segment.len());
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if is_arabic_char(c) || c == '\n' {
            out.push(c);
            index += 1;
            continue;
        }
        if is_isolate_start(c) {
            if let Some(close) = isolate_end(&chars, index) {
                let inner: String = chars[index + 1..close].iter().collect();
                out.push(c);
                if c == LEFT_TO_RIGHT_ISOLATE || !inner.chars().any(is_arabic_char) {
                    for ch in inner.chars().rev() {
                        out.push(mirror_bracket(ch));
                    }
                } else {
                    out.push_str(&arabic_segment(&inner));
                }
                out.push(POP_DIRECTIONAL_ISOLATE);
                index = close + 1;
                continue;
            }
            out.push(c);
            index += 1;
            continue;
        }
        if c == POP_DIRECTIONAL_ISOLATE {
            out.push(c);
            index += 1;
            continue;
        }
        if c == '(' || c == '[' {
            if let Some(close) = matching_bracket(&chars, index) {
                let group = &chars[index..=close];
                if !group.iter().any(|&ch| is_arabic_char(ch))
                    && group.iter().any(|&ch| is_ltr_strong(ch))
                {
                    for &ch in group.iter().rev() {
                        out.push(mirror_bracket(ch));
                    }
                    index = close + 1;
                    continue;
                }
            }
        }
        if is_bracket(c) {
            out.push(c);
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len()
            && !is_arabic_char(chars[index])
            && !is_bracket(chars[index])
            && chars[index] != '\n'
            && !is_isolate_start(chars[index])
        {
            index += 1;
        }
        let chunk = &chars[start..index];
        let Some(first) = chunk.iter().position(|&ch| is_ltr_strong(ch)) else {
            out.extend(chunk);
            continue;
        };
        let last = chunk
            .iter()
            .rposition(|&ch| is_ltr_strong(ch))
            .unwrap_or(first);
        let mut left = first;
        let mut right = last;
        while left > 0 && !chunk[left - 1].is_whitespace() {
            left -= 1;
        }
        while right + 1 < chunk.len() && !chunk[right + 1].is_whitespace() {
            right += 1;
        }
        // Sentence-final punctuation belongs to the RTL sentence unless another
        // LTR unit continues the same LTR sentence right after this chunk.
        let mut unit_end = right;
        if !follows_ltr_unit(&chars, index) {
            while unit_end > last && is_sentence_punctuation(chunk[unit_end]) {
                unit_end -= 1;
            }
        }
        out.extend(&chunk[..left]);
        for &ch in chunk[left..=unit_end].iter().rev() {
            out.push(ch);
        }
        out.extend(&chunk[unit_end + 1..]);
    }
    out
}

/// Pre-reverses embedded LTR units of one line and forces RTL shaping with an
/// Arabic letter mark (U+061C) when the line does not open with an Arabic word.
/// egui shapes each `\n`-delimited paragraph separately, so every RTL line needs
/// its own ALM; a line without Arabic is left untouched. `·` separates clauses
/// outside explicit Unicode isolates (LRI/FSI … PDI), so isolated shortcuts
/// and count pairs stay atomic while clauses keep their RTL order.
fn arabic_line(line: &str) -> String {
    if !line.chars().any(is_arabic_char) {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + 3);
    if !first_alphabetic_is_arabic(line) {
        out.push(ARABIC_LETTER_MARK);
    }
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut first_segment = true;
    for (index, ch) in line.char_indices() {
        if is_isolate_start(ch) {
            depth += 1;
        } else if ch == POP_DIRECTIONAL_ISOLATE {
            depth = depth.saturating_sub(1);
        } else if ch == '·' && depth == 0 {
            if !first_segment {
                out.push('·');
            }
            out.push_str(&arabic_segment(&line[start..index]));
            start = index + ch.len_utf8();
            first_segment = false;
        }
    }
    if !first_segment {
        out.push('·');
    }
    out.push_str(&arabic_segment(&line[start..]));
    out
}

/// egui lays out a whole shaped run left-to-right; for RTL-base text HarfBuzz
/// reverses every character and mirrors brackets. Pre-reverse each embedded
/// LTR unit (and mirror its paired brackets) so shortcut hints keep the right
/// clause, then force RTL with an Arabic letter mark (U+061C) on each line that
/// opens with a size/number/Latin word instead of an Arabic word. Lines are
/// compensated independently because epaint splits paragraphs on `\n` before
/// shaping and guesses direction per paragraph.
fn arabic_display(text: &str) -> String {
    if !text.chars().any(is_arabic_char) {
        return text.to_owned();
    }
    text.split('\n')
        .map(arabic_line)
        .collect::<Vec<_>>()
        .join("\n")
}

static ARABIC_DISPLAY: OnceLock<HashMap<TextKey, &'static str>> = OnceLock::new();

fn arabic_catalog() -> &'static HashMap<TextKey, &'static str> {
    ARABIC_DISPLAY.get_or_init(|| {
        ALL_KEYS
            .iter()
            .map(|&key| {
                let raw = ar::s(key);
                let text = if raw.contains('{') {
                    raw.to_owned()
                } else {
                    arabic_display(raw)
                };
                let text: &'static str = Box::leak(text.into_boxed_str());
                (key, text)
            })
            .collect()
    })
}

/// Returns the catalog text for `key` without per-frame allocation. Arabic
/// static entries are pre-compensated for egui's missing BiDi reordering.
pub fn t(lang: UiLanguage, key: TextKey) -> &'static str {
    if lang == UiLanguage::Ar {
        return arabic_catalog()
            .get(&key)
            .copied()
            .unwrap_or_else(|| ar::s(key));
    }
    raw_catalog(lang, key)
}

/// Applies the same Arabic BiDi compensation to a composed dynamic string.
/// Use this for user-facing text that was assembled without [`fill`].
pub fn display_text(lang: UiLanguage, text: &str) -> String {
    if lang == UiLanguage::Ar {
        arabic_display(text)
    } else {
        text.to_owned()
    }
}

/// Wraps a mixed-direction piece in a first-strong isolate for Arabic display
/// composition so separators around it stay in the RTL sentence.
pub fn isolate(lang: UiLanguage, text: &str) -> String {
    if lang == UiLanguage::Ar {
        format!("\u{2068}{text}\u{2069}")
    } else {
        text.to_owned()
    }
}

/// Raw, uncompensated catalog text. Use with [`fill_raw`] when composing
/// several translated pieces into one string, then apply [`display_text`] once.
pub fn raw_t(lang: UiLanguage, key: TextKey) -> &'static str {
    raw_catalog(lang, key)
}

/// Like [`fill`] but without Arabic display compensation. Call [`display_text`]
/// once on the finished composition.
pub fn fill_raw(lang: UiLanguage, key: TextKey, args: &[(&str, &str)]) -> String {
    let template = raw_catalog(lang, key);
    if !template.contains('{') {
        return template.to_owned();
    }
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let name = &after[..close];
        if let Some((_, value)) = args.iter().find(|(arg, _)| *arg == name) {
            out.push_str(value);
        } else {
            out.push('{');
            out.push_str(name);
            out.push('}');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Replaces `{name}` placeholders for `key` with the matching argument values.
///
/// Placeholder names match entries in `args` exactly. Unknown placeholders are
/// preserved so a missing argument stays visible instead of being dropped.
/// Replacement text is appended verbatim and never rescanned.
pub fn fill(lang: UiLanguage, key: TextKey, args: &[(&str, &str)]) -> String {
    display_text(lang, &fill_raw(lang, key, args))
}

/// Fills a single count: accepts templates using `{count}` or `{0}`.
pub fn count(lang: UiLanguage, key: TextKey, count: usize) -> String {
    let value = count.to_string();
    fill(lang, key, &[("count", &value), ("0", &value)])
}

/// Fills a single name: accepts templates using `{name}` or `{0}`.
pub fn name(lang: UiLanguage, key: TextKey, name: &str) -> String {
    fill(lang, key, &[("name", name), ("0", name)])
}

/// Fills two counts: accepts `{first}`/`{second}` or `{0}`/`{1}`.
pub fn two_counts(lang: UiLanguage, key: TextKey, first: usize, second: usize) -> String {
    let a = first.to_string();
    let b = second.to_string();
    fill(
        lang,
        key,
        &[("first", &a), ("second", &b), ("0", &a), ("1", &b)],
    )
}

/// Fills a single error/message: accepts `{error}`, `{message}` or `{0}`.
pub fn error(lang: UiLanguage, key: TextKey, message: &str) -> String {
    fill(
        lang,
        key,
        &[("error", message), ("message", message), ("0", message)],
    )
}

/// Fills a pre-formatted byte size: accepts `{bytes}` or `{0}`.
pub fn bytes(lang: UiLanguage, key: TextKey, formatted: &str) -> String {
    fill(lang, key, &[("bytes", formatted), ("0", formatted)])
}

/// Fills a pre-formatted duration: accepts `{duration}` or `{0}`.
pub fn duration(lang: UiLanguage, key: TextKey, formatted: &str) -> String {
    fill(lang, key, &[("duration", formatted), ("0", formatted)])
}

/// Bare noun kinds whose singular and plural forms are catalog keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NounKind {
    App,
    File,
    Folder,
    Item,
}

impl NounKind {
    const fn singular(self) -> TextKey {
        match self {
            Self::App => TextKey::NounApp,
            Self::File => TextKey::NounFile,
            Self::Folder => TextKey::NounFolder,
            Self::Item => TextKey::NounItem,
        }
    }

    const fn plural(self) -> TextKey {
        match self {
            Self::App => TextKey::NounApps,
            Self::File => TextKey::NounFiles,
            Self::Folder => TextKey::NounFolders,
            Self::Item => TextKey::NounItems,
        }
    }
}

/// Slavic (Russian and Ukrainian) CLDR cardinal plural category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlavicPlural {
    One,
    Few,
    Many,
}

const fn slavic_plural(count: usize) -> SlavicPlural {
    let mod100 = count % 100;
    let mod10 = count % 10;
    if mod10 == 1 && mod100 != 11 {
        SlavicPlural::One
    } else if matches!(mod10, 2..=4) && !matches!(mod100, 12..=14) {
        SlavicPlural::Few
    } else {
        SlavicPlural::Many
    }
}

/// Returns the catalog singular or plural bare noun for `count`.
pub fn noun(lang: UiLanguage, count: usize, kind: NounKind) -> &'static str {
    match lang {
        UiLanguage::Ru => match slavic_plural(count) {
            SlavicPlural::One => t(lang, kind.singular()),
            SlavicPlural::Few => t(lang, kind.plural()),
            SlavicPlural::Many => ru::noun_many(kind),
        },
        UiLanguage::Uk => match slavic_plural(count) {
            SlavicPlural::One => t(lang, kind.singular()),
            SlavicPlural::Few => t(lang, kind.plural()),
            SlavicPlural::Many => uk::noun_many(kind),
        },
        _ => t(
            lang,
            if count == 1 {
                kind.singular()
            } else {
                kind.plural()
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<&str> {
        let mut names = BTreeSet::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                break;
            };
            let token = &after[..close];
            let name = token.split(':').next().unwrap_or(token);
            names.insert(name);
            rest = &after[close + 1..];
        }
        names
    }

    fn placeholder_tokens(text: &str) -> Vec<&str> {
        let mut tokens = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                break;
            };
            tokens.push(&rest[open..open + close + 2]);
            rest = &after[close + 1..];
        }
        tokens.sort_unstable();
        tokens
    }

    #[test]
    fn language_codes_round_trip_and_endonyms_are_exact() {
        assert_eq!(ALL.len(), 11);
        assert_eq!(UiLanguage::default(), UiLanguage::En);
        for &lang in ALL {
            assert_eq!(UiLanguage::from_code(lang.code()), Some(lang));
            assert_eq!(
                UiLanguage::from_code(&lang.code().to_ascii_uppercase()),
                Some(lang)
            );
            assert!(UiLanguage::from_code(&format!("  {}  ", lang.code())).is_some());
            assert!(!lang.endonym().is_empty());
            assert_eq!(lang.is_rtl(), lang == UiLanguage::Ar);
        }
        let endonyms: Vec<_> = ALL.iter().map(|lang| lang.endonym()).collect();
        assert_eq!(
            endonyms,
            [
                "English",
                "Українська",
                "简体中文",
                "Türkçe",
                "हिन्दी",
                "Español",
                "العربية",
                "Français",
                "Português",
                "Bahasa Indonesia",
                "Русский",
            ]
        );
        assert_eq!(UiLanguage::from_code("klingon"), None);
        assert_eq!(UiLanguage::from_code(""), None);
    }

    #[test]
    fn language_serde_uses_stable_codes_and_unknown_falls_back_to_english() {
        for &lang in ALL {
            let json = serde_json::to_string(&lang).unwrap();
            assert_eq!(json, format!("\"{}\"", lang.code()));
            assert_eq!(serde_json::from_str::<UiLanguage>(&json).unwrap(), lang);
        }
        assert_eq!(
            serde_json::from_str::<UiLanguage>("\"zh-cn\"").unwrap(),
            UiLanguage::ZhCn
        );
        assert_eq!(
            serde_json::from_str::<UiLanguage>("\" ZH-CN \"").unwrap(),
            UiLanguage::ZhCn
        );
        assert_eq!(
            serde_json::from_str::<UiLanguage>("\"klingon\"").unwrap(),
            UiLanguage::En
        );
        assert_eq!(
            serde_json::from_str::<UiLanguage>("null").unwrap(),
            UiLanguage::En
        );
        assert_eq!(
            serde_json::from_str::<UiLanguage>("17").unwrap(),
            UiLanguage::En
        );

        #[derive(serde::Deserialize)]
        struct Holder {
            #[serde(default)]
            language: UiLanguage,
        }
        assert_eq!(
            serde_json::from_str::<Holder>("{}").unwrap().language,
            UiLanguage::En
        );
        assert_eq!(
            serde_json::from_str::<Holder>("{\"language\":\"ru\"}")
                .unwrap()
                .language,
            UiLanguage::Ru
        );
    }

    #[test]
    fn english_catalog_is_complete_named_template_text() {
        assert!(!ALL_KEYS.is_empty());
        let mut seen = BTreeSet::new();
        for &key in ALL_KEYS {
            assert!(seen.insert(key), "duplicate key in ALL_KEYS: {key:?}");
            let text = t(UiLanguage::En, key);
            assert!(!text.is_empty(), "{key:?} has no English text");
            assert!(
                !placeholders(text).contains(""),
                "{key:?} still has an empty (positional) placeholder: {text:?}"
            );
            assert_ne!(text, UNTRANSLATED);
        }
    }

    #[test]
    fn fill_replaces_known_arguments_once_without_rescanning() {
        let key = ALL_KEYS
            .iter()
            .copied()
            .find(|key| t(UiLanguage::En, *key) == "Added portable folder: {0}")
            .expect("template for the added-portable-folder notice");
        assert_eq!(
            fill(UiLanguage::En, key, &[("0", "C:\\Apps")]),
            "Added portable folder: C:\\Apps"
        );
        // Unknown arguments leave the placeholder visible; replacement values
        // are never rescanned (no recursive expansion).
        assert_eq!(
            fill(UiLanguage::En, key, &[("0", "{0}")]),
            "Added portable folder: {0}"
        );
        assert_eq!(
            fill(UiLanguage::En, key, &[("other", "x")]),
            "Added portable folder: {0}"
        );
        assert_eq!(count(UiLanguage::En, key, 3), "Added portable folder: 3");
        assert_eq!(
            name(UiLanguage::En, key, "RBU"),
            "Added portable folder: RBU"
        );

        let versions = ALL_KEYS
            .iter()
            .copied()
            .find(|key| t(UiLanguage::En, *key) == "v{0} → v{1}")
            .expect("template for the update versions");
        assert_eq!(two_counts(UiLanguage::En, versions, 1, 2), "v1 → v2");
    }

    #[test]
    fn translated_catalogs_match_english_placeholders() {
        for &lang in ALL {
            if lang == UiLanguage::En {
                continue;
            }
            for &key in ALL_KEYS {
                let text = raw_catalog(lang, key);
                if text == UNTRANSLATED {
                    continue;
                }
                assert_eq!(
                    placeholders(text),
                    placeholders(raw_catalog(UiLanguage::En, key)),
                    "{lang:?} changed the placeholders of {key:?}: {text:?}"
                );
                assert_eq!(
                    placeholder_tokens(text),
                    placeholder_tokens(raw_catalog(UiLanguage::En, key)),
                    "{lang:?} changed the exact placeholder tokens of {key:?}: {text:?}"
                );
            }
        }
    }

    #[test]
    fn catalogs_are_fully_translated() {
        let missing: Vec<_> = ALL
            .iter()
            .filter(|&&lang| lang != UiLanguage::En)
            .flat_map(|&lang| {
                ALL_KEYS
                    .iter()
                    .map(move |&key| (lang, key))
                    .filter(|(lang, key)| raw_catalog(*lang, *key) == UNTRANSLATED)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "{} catalog entries still return UNTRANSLATED (first: {:?}); fill every non-English catalog module before shipping",
            missing.len(),
            missing.first()
        );
    }

    #[test]
    fn catalog_text_has_no_unintended_control_characters() {
        for &lang in ALL {
            for &key in ALL_KEYS {
                let text = raw_catalog(lang, key);
                assert!(!text.is_empty(), "{lang:?} {key:?} is empty");
                assert_ne!(text, UNTRANSLATED, "{lang:?} {key:?} is untranslated");
                assert!(
                    !text.contains('\t'),
                    "{lang:?} {key:?} contains a tab: {text:?}"
                );
                let unexpected: Vec<char> = text
                    .chars()
                    .filter(|c| c.is_control() && *c != '\n')
                    .collect();
                assert!(
                    unexpected.is_empty(),
                    "{lang:?} {key:?} contains control characters {unexpected:?}: {text:?}"
                );
            }
        }
    }

    #[test]
    fn technical_path_templates_keep_single_backslashes() {
        for &lang in ALL {
            let drive = raw_catalog(lang, TextKey::FiltersDrive);
            assert!(drive.ends_with('\\'));
            assert!(!drive.ends_with("\\\\"));
            assert!(
                raw_catalog(lang, TextKey::DeadRegistryATimestampedRegBackupIsWrittenTo)
                    .contains(r"%LOCALAPPDATA%\rbu\backups\")
            );
            for key in [
                TextKey::StartupConfirmRBUSavesACopyInLOCALAPPDATABu,
                TextKey::StartupConfirmThisRemovesTheSelectedEntriesIncludingStartup,
                TextKey::WizardLeftoversRBUSavesACopyInLOCALAPPDATABu,
            ] {
                let text = raw_catalog(lang, key);
                assert!(
                    !text.contains("startup-backups"),
                    "{lang:?} {key:?} still references obsolete startup-backups: {text:?}"
                );
                assert!(
                    text.contains(r"%LOCALAPPDATA%\rbu\quarantine"),
                    "{lang:?} {key:?} missing user quarantine path: {text:?}"
                );
                assert!(
                    text.contains(r"%ProgramData%\RBU-Recovery-v1\<SID>\quarantine"),
                    "{lang:?} {key:?} missing machine quarantine path: {text:?}"
                );
                assert!(
                    text.contains("rbu quarantine restore"),
                    "{lang:?} {key:?} missing restore command: {text:?}"
                );
            }
            for (key, expected) in [
                (TextKey::TreemapEaGames, r"\ea games\"),
                (TextKey::TreemapEpicGames, r"\epic games\"),
                (TextKey::TreemapGogGalaxyGames, r"\gog galaxy\games\"),
                (TextKey::TreemapIotGames, r"\riot games\"),
                (TextKey::TreemapOriginGames, r"\origin games\"),
                (
                    TextKey::TreemapUbisoftGameLauncherGames,
                    r"\ubisoft game launcher\games\",
                ),
            ] {
                assert_eq!(raw_catalog(lang, key), expected);
            }
        }
    }

    #[test]
    fn arabic_display_precompensates_embedded_ltr_runs() {
        assert_eq!(arabic_display("تطبيقات Store"), "تطبيقات erotS");
        assert_eq!(arabic_display("ميزات Windows"), "ميزات swodniW");
        assert_eq!(arabic_display("يزيد 175.8 MB"), "يزيد BM 8.571");
        assert_eq!(arabic_display("تطبيقات"), "تطبيقات");
        assert_eq!(arabic_display("175.8 MB"), "175.8 MB");
        assert_eq!(arabic_display("RBU"), "RBU");
        assert_eq!(
            arabic_display(r"النسخ في %LOCALAPPDATA%\rbu\backups\ قبل"),
            r"النسخ في \spukcab\ubr\%ATADPPALACOL% قبل"
        );
    }

    #[test]
    fn arabic_display_mirrors_paired_brackets_around_ltr_values() {
        assert_eq!(
            arabic_display("معروض: 9 (5.7 GB) · الإجمالي: 9"),
            "معروض: 9 (BG 7.5) · الإجمالي: 9"
        );
        assert_eq!(arabic_display("العدد (1)"), "العدد (1)");
        assert_eq!(arabic_display("الحجم [5.7 GB]"), "الحجم [BG 7.5]");
        let compensated = arabic_display("معروض: 9 (5.7 GB)");
        assert!(!compensated.contains(")5.7"), "{compensated:?}");
    }

    #[test]
    fn arabic_display_keeps_count_pairs_and_isolated_shortcuts_atomic() {
        // The isolated count pair stays one LTR unit, so the footer reads
        // "3 · 6" instead of the reversed "6 · 3" (which looked like 6.3).
        let footer = fill(
            UiLanguage::Ar,
            TextKey::BottomBarEnabledStartupItems,
            &[("enabled", "3"), ("total", "6")],
        );
        assert_eq!(footer, "تم تمكين \u{2066}6 · 3\u{2069} عنصر بدء التشغيل");
        // Explicit LRI isolates keep each shortcut paired with its own clause.
        let hint = t(UiLanguage::Ar, TextKey::BottomBarF5RescanCtrlFSearch);
        assert_eq!(
            hint,
            "إعادة الفحص باستخدام \u{2066}5F\u{2069} · \u{2066}F+lrtC\u{2069} للبحث"
        );
        let rows = laid_out_rows(hint, 6_000.0);
        assert_eq!(rows.len(), 1);
        let visual: String = rows[0].iter().collect();
        let ctrl = visual.find("Ctrl+F").expect("Ctrl+F");
        let f5 = visual.find("F5").expect("F5");
        assert!(
            ctrl < f5,
            "RTL reading must meet F5 (rescan) before Ctrl+F: {visual:?}"
        );
        assert!(visual.contains("Ctrl+F · F5"), "{visual:?}");
    }

    fn laid_out_rows(text: &str, wrap_width: f32) -> Vec<Vec<char>> {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut rows = Vec::new();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = egui::text::LayoutJob::simple(
                text.to_owned(),
                egui::FontId::proportional(11.0),
                egui::Color32::WHITE,
                wrap_width,
            );
            let galley = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
            rows = galley
                .rows
                .iter()
                .map(|row| {
                    row.glyphs
                        .iter()
                        // Skip zero-width continuation padding and the ALM.
                        .filter(|glyph| glyph.advance_width > 0.0 && glyph.chr != '\u{061C}')
                        .map(|glyph| glyph.chr)
                        .collect()
                })
                .collect();
        });
        rows
    }

    #[test]
    fn arabic_display_keeps_mixed_failure_banner_in_logical_order() {
        // The banner composes raw pieces and compensates the whole line once:
        // compensating the exit fragment alone double-reverses it.
        let exit = fill_raw(UiLanguage::Ar, TextKey::CommonExit, &[("code", "1603")]);
        assert_eq!(exit, "خروج 1603");
        let banner = format!(
            "{} — {} — {}",
            isolate(UiLanguage::Ar, "Northwind Weather"),
            exit,
            isolate(
                UiLanguage::Ar,
                "A fatal error occurred during removal. (0x643)"
            )
        );
        let shown = display_text(UiLanguage::Ar, &banner);
        assert_eq!(
            shown,
            "\u{061C}\u{2068}rehtaeW dniwhtroN\u{2069} — خروج 3061 — \u{2068}(346x0) .lavomer gnirud derrucco rorre lataf A\u{2069}"
        );

        // epaint glyph order is visual left-to-right: the name is rightmost
        // (RTL reading starts there), the message is leftmost, and the exit
        // phrase keeps its code next to the label and its parenthetical intact.
        let rows = laid_out_rows(&shown, 6_000.0);
        assert_eq!(rows.len(), 1);
        let visual: String = rows[0].iter().collect();
        assert!(visual.ends_with("Northwind Weather"), "{visual:?}");
        assert!(
            visual.contains("A fatal error occurred during removal."),
            "{visual:?}"
        );
        assert!(visual.contains("1603 جورخ"), "{visual:?}");
        assert!(visual.contains("removal. )0x643("), "{visual:?}");
        assert!(!visual.contains(")0x643( 1603"), "{visual:?}");
        assert!(!visual.contains("3061"), "{visual:?}");
    }

    #[test]
    fn arabic_multiline_settings_helper_keeps_logical_line_order() {
        // epaint wraps RTL paragraphs in visual glyph order, which would put
        // the logical tail on the first row. The helper therefore uses an
        // explicit paragraph break between its two sentences.
        let shown = t(
            UiLanguage::Ar,
            TextKey::SettingsAutoUsesYourDefaultBrowserSOwn,
        );
        assert_eq!(
            shown,
            "يستخدم الوضع التلقائي البحث الخاص بالمتصفح الافتراضي، مع خيار elgooG الاحتياطي.\nتفتح المحركات الصريحة عنوان LRU للبحث المشفر الخاص بها."
        );
        let rows = laid_out_rows(shown, 6_000.0);
        assert_eq!(rows.len(), 2);
        let top: String = rows[0].iter().collect();
        let bottom: String = rows[1].iter().collect();
        assert!(top.contains("Google") && !top.contains("URL"), "{top:?}");
        assert!(
            bottom.contains("URL") && !bottom.contains("Google"),
            "{bottom:?}"
        );
    }

    #[test]
    fn arabic_display_forces_rtl_on_later_lines_only() {
        assert_eq!(
            arabic_display("عربي\nNorthwind — خروج"),
            "عربي\n\u{061C}dniwhtroN — خروج"
        );
        assert_eq!(arabic_display("عربي\nEnglish\n"), "عربي\nEnglish\n");
    }

    #[test]
    fn arabic_startup_footer_and_size_punctuation_render_in_rtl_order() {
        let footer = fill(
            UiLanguage::Ar,
            TextKey::BottomBarEnabledStartupItems,
            &[("enabled", "3"), ("total", "6")],
        );
        let rows = laid_out_rows(&footer, 6_000.0);
        assert_eq!(rows.len(), 1);
        let visual: String = rows[0].iter().collect();
        assert!(visual.contains("3 · 6"), "{visual:?}");
        assert!(!visual.contains("6 · 3"), "{visual:?}");

        let selected = fill(
            UiLanguage::Ar,
            TextKey::WizardLeftoversLogicalSizeSelected,
            &[("0", "175.8 MB")],
        );
        let rows = laid_out_rows(&selected, 6_000.0);
        assert_eq!(rows.len(), 1);
        let visual: String = rows[0].iter().collect();
        assert!(visual.starts_with(".175.8 MB"), "{visual:?}");
        assert!(!visual.contains("BM 8.571"), "{visual:?}");

        // Clauses separated by `·` outside isolates keep their RTL order.
        let summary = format!(
            "{}{}{}",
            fill_raw(
                UiLanguage::Ar,
                TextKey::WizardLeftoversOfSelected,
                &[("count", "1"), ("total", "1")],
            ),
            " · 175.8 MB",
            fill_raw(
                UiLanguage::Ar,
                TextKey::WizardLeftoversUnavailable,
                &[("unavailable", "1")],
            ),
        );
        assert_eq!(
            display_text(UiLanguage::Ar, &summary),
            "تم تحديد 1 من 1 · BM 8.571 · غير متاح: 1"
        );
    }

    #[test]
    fn arabic_wording_catches_stay_fixed() {
        assert_eq!(raw_t(UiLanguage::Ar, TextKey::CommonTheme), "السمة");
        assert_eq!(raw_t(UiLanguage::Ar, TextKey::SettingsAppearance), "المظهر");
        assert_eq!(raw_t(UiLanguage::Ar, TextKey::StartupStateRun), "Run");
        assert_eq!(
            raw_t(UiLanguage::Ar, TextKey::StartupInspectorMachineEveryUser),
            "الجهاز — لكل مستخدم"
        );
        for &key in ALL_KEYS {
            let text = raw_t(UiLanguage::Ar, key);
            assert!(!text.contains("(عمليات)"), "{key:?}: {text}");
            assert!(!text.contains("الآلة"), "{key:?}: {text}");
            assert!(!text.contains("ممكّن"), "{key:?}: {text}");
        }
    }

    #[test]
    fn arabic_display_forces_rtl_for_value_leading_summary() {
        let text = fill(
            UiLanguage::Ar,
            TextKey::TreemapAcrossApps,
            &[("0", "5.7 GB"), ("1", "9")],
        );
        assert_eq!(text, "\u{061C}BG 7.5 عبر 9 تطبيقات");
    }

    #[test]
    fn raw_fill_then_display_compensates_exactly_once() {
        // A translated argument must be raw when it is substituted into another
        // template; compensating the finished string once keeps "Windows" intact.
        let label = raw_t(UiLanguage::Ar, TextKey::CommonWindowsFeatures);
        assert_eq!(label, "ميزات Windows");
        assert_eq!(
            fill_raw(UiLanguage::Ar, TextKey::CommonText, &[("label", label)]),
            "ميزات Windows ×"
        );
        assert_eq!(
            fill(UiLanguage::Ar, TextKey::CommonText, &[("label", label)]),
            "ميزات swodniW ×"
        );
    }

    #[test]
    fn arabic_catalog_values_start_with_arabic_text() {
        for &key in ALL_KEYS {
            let text = raw_catalog(UiLanguage::Ar, key);
            if !text.chars().any(is_arabic_char) {
                continue;
            }
            let trimmed = text.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '{');
            let first = trimmed
                .chars()
                .next()
                .unwrap_or_else(|| panic!("{key:?} has no visible first character: {text:?}"));
            if first == '{' {
                // Value-leading templates are supported: display_text prepends
                // an Arabic letter mark to force the Arabic shape direction.
                let sample = fill(
                    UiLanguage::Ar,
                    key,
                    &[
                        ("0", "1"),
                        ("1", "2"),
                        ("2", "3"),
                        ("3", "4"),
                        ("4", "5"),
                        ("5", "6"),
                        ("6", "7"),
                        ("7", "8"),
                        ("8", "9"),
                        ("9", "0"),
                    ],
                );
                assert!(
                    sample.starts_with('\u{061C}') || first_alphabetic_is_arabic(&sample),
                    "{key:?} starts with a placeholder and did not get RTL shaping: {text:?}"
                );
                continue;
            }
            if first.is_alphabetic() {
                assert!(
                    is_arabic_char(first),
                    "{key:?} starts with a non-Arabic letter: {text:?}"
                );
            } else {
                assert!(
                    trimmed
                        .chars()
                        .find(|c| c.is_alphabetic())
                        .is_some_and(is_arabic_char),
                    "{key:?} leads with digits but has no Arabic word later: {text:?}"
                );
            }
        }
    }

    #[test]
    fn v30_startup_backup_hints_match_real_quarantine_paths() {
        use std::path::Path;

        let user_quarantine = rbu_core::footprint::quarantine_root_in(Path::new("%LOCALAPPDATA%"));
        let machine_quarantine =
            rbu_core::footprint::machine_recovery_sid_root_in(Path::new("%ProgramData%"), "<SID>")
                .join(rbu_core::footprint::QUARANTINE_DIR_NAME);
        let user_path = user_quarantine.to_string_lossy();
        let machine_path = machine_quarantine.to_string_lossy();
        assert_eq!(user_path, r"%LOCALAPPDATA%\rbu\quarantine");
        assert_eq!(
            machine_path,
            r"%ProgramData%\RBU-Recovery-v1\<SID>\quarantine"
        );

        for &lang in ALL {
            for key in [
                TextKey::StartupConfirmRBUSavesACopyInLOCALAPPDATABu,
                TextKey::StartupConfirmThisRemovesTheSelectedEntriesIncludingStartup,
                TextKey::WizardLeftoversRBUSavesACopyInLOCALAPPDATABu,
            ] {
                let text = raw_catalog(lang, key);
                assert!(
                    !text.contains("startup-backups"),
                    "{lang:?} {key:?}: {text}"
                );
                assert!(
                    text.contains(user_path.as_ref()),
                    "{lang:?} {key:?}: {text}"
                );
                assert!(
                    text.contains(machine_path.as_ref()),
                    "{lang:?} {key:?}: {text}"
                );
                assert!(
                    text.contains("rbu quarantine restore"),
                    "{lang:?} {key:?}: {text}"
                );
            }
        }
    }

    #[test]
    fn v32_russian_and_ukrainian_plural_forms_cover_all_categories() {
        let ru_cases = [
            (0, "приложений", "файлов", "папок", "элементов"),
            (1, "приложение", "файл", "папка", "элемент"),
            (2, "приложения", "файла", "папки", "элемента"),
            (5, "приложений", "файлов", "папок", "элементов"),
            (11, "приложений", "файлов", "папок", "элементов"),
            (21, "приложение", "файл", "папка", "элемент"),
            (22, "приложения", "файла", "папки", "элемента"),
            (25, "приложений", "файлов", "папок", "элементов"),
            (111, "приложений", "файлов", "папок", "элементов"),
        ];
        for (count, app, file, folder, item) in ru_cases {
            assert_eq!(
                noun(UiLanguage::Ru, count, NounKind::App),
                app,
                "ru {count}"
            );
            assert_eq!(
                noun(UiLanguage::Ru, count, NounKind::File),
                file,
                "ru {count}"
            );
            assert_eq!(
                noun(UiLanguage::Ru, count, NounKind::Folder),
                folder,
                "ru {count}"
            );
            assert_eq!(
                noun(UiLanguage::Ru, count, NounKind::Item),
                item,
                "ru {count}"
            );
        }

        let uk_cases = [
            (0, "програм", "файлів", "папок", "елементів"),
            (1, "програма", "файл", "папка", "елемент"),
            (2, "програми", "файли", "папки", "елементи"),
            (5, "програм", "файлів", "папок", "елементів"),
            (11, "програм", "файлів", "папок", "елементів"),
            (21, "програма", "файл", "папка", "елемент"),
            (22, "програми", "файли", "папки", "елементи"),
            (25, "програм", "файлів", "папок", "елементів"),
            (111, "програм", "файлів", "папок", "елементів"),
        ];
        for (count, app, file, folder, item) in uk_cases {
            assert_eq!(
                noun(UiLanguage::Uk, count, NounKind::App),
                app,
                "uk {count}"
            );
            assert_eq!(
                noun(UiLanguage::Uk, count, NounKind::File),
                file,
                "uk {count}"
            );
            assert_eq!(
                noun(UiLanguage::Uk, count, NounKind::Folder),
                folder,
                "uk {count}"
            );
            assert_eq!(
                noun(UiLanguage::Uk, count, NounKind::Item),
                item,
                "uk {count}"
            );
        }
    }

    #[test]
    fn v34_indonesian_startup_manager_hints_use_di_and_format_placeholders() {
        let click = t(
            UiLanguage::Id,
            TextKey::StartupStateClickToOpenInStartupManager,
        );
        assert_eq!(click, "\nKlik untuk membuka di Startup Manager");
        assert!(!click.contains("pada tahun"));

        let open = fill(
            UiLanguage::Id,
            TextKey::StartupStateOpenInStartupManager,
            &[
                ("0", "App"),
                ("1", "Aktif"),
                ("2", "Run"),
                ("3", "Pengguna"),
            ],
        );
        assert_eq!(
            open,
            "App — Aktif · Run · Pengguna · buka di Startup Manager"
        );
        assert!(!open.contains("pada tahun"));
    }
}
