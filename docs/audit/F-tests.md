# Указатель к проверкам

Статические заголовки тестов, бенчмарков и fuzz-функций. Динамические наборы, подслучаи и прогоны разных ОС отдельно не подсчитаны.

| Стек | Тест | Источник |
| --- | --- | --- |
| Go | TestACPWindowsNpmLauncher | internal/acp/process_windows_test.go:12 |
| Go | TestACPFixture | internal/acp/run_test.go:16 |
| Go | TestACPScopedRunWithPermissionAndResume | internal/acp/run_test.go:186 |
| Go | TestACPRequiresLiveGrantAndValidCommand | internal/acp/run_test.go:264 |
| Go | TestAgentMCPChild | internal/agentmcp/mcp_test.go:23 |
| Go | TestAgentMCPClientRoundTrip | internal/agentmcp/mcp_test.go:33 |
| Go | TestAgentMCPGrantGuardsAndRevocation | internal/agentmcp/mcp_test.go:106 |
| Go | TestAgentMCPResetReleasesPending | internal/agentmcp/mcp_test.go:170 |
| Go | TestPairedAgentStdioLifetimeAndScopes | internal/agentmcp/paired_test.go:60 |
| Go | TestPairedAgentRejectsTamperedOrNonlocalLocator | internal/agentmcp/paired_test.go:194 |
| Go | TestSealAndRestore | internal/backupvault/backup_test.go:38 |
| Go | TestOpenWithUnlockedKey | internal/backupvault/backup_test.go:71 |
| Go | TestArchiveIntegrity | internal/backupvault/backup_test.go:102 |
| Go | TestRejectInvalidInput | internal/backupvault/backup_test.go:158 |
| Go | TestRecoveryFixture | internal/backupvault/backup_test.go:189 |
| Go | TestAgentMCPRejectLockedWorkspace | internal/client/agent_mcp_test.go:9 |
| Go | TestACPBridgeRejectsRevokedGrant | internal/client/agent_mcp_test.go:25 |
| Go | TestPairedAgentRegistration | internal/client/agent_pair_test.go:61 |
| Go | TestPairedAgentRevokedByFailedCatalogReload | internal/client/agent_pair_test.go:118 |
| Go | TestSaveNoteAttachment | internal/client/files_test.go:16 |
| Go | TestSessionLockRevokesAttachmentPicker | internal/client/files_test.go:68 |
| Go | TestFolderNativeMergeAcrossDevices | internal/client/folder_merge_test.go:45 |
| Go | TestEncryptedDataTextSpliceReachesSecondClient | internal/client/folder_merge_test.go:174 |
| Go | TestReleasedFolderOfflineEditsReachSecondDesktop | internal/client/folder_replica_test.go:38 |
| Go | TestRemoteBranchAfterBothAppsClosed | internal/client/folder_replica_test.go:183 |
| Go | TestLateObjectsAndEmbeddedImageReuse | internal/client/folder_replica_test.go:287 |
| Go | TestLateMergeParentPreservesRevertedEditOnThreeDevices | internal/client/folder_replica_test.go:360 |
| Go | TestDeleteBeforeFirstPollPreservesUnmergedBranch | internal/client/folder_replica_test.go:442 |
| Go | TestFolderReviewTracksLatestPeerEdit | internal/client/folder_replica_test.go:475 |
| Go | TestConcurrentOppositeResolutionsKeepBothVersions | internal/client/folder_replica_test.go:531 |
| Go | TestSyncEnrollmentRequiresTheSameUnlockedSession | internal/client/folder_server_test.go:33 |
| Go | TestJoinCommitsOnlyInOriginalSession | internal/client/folder_server_test.go:87 |
| Go | TestConnectRechecksSessionBeforePublishing | internal/client/folder_server_test.go:142 |
| Go | TestDefaultProjectRequiresDisconnectBeforeSwitchingServers | internal/client/folder_server_test.go:173 |
| Go | TestEncryptedAttachmentThroughServer | internal/client/folder_server_test.go:216 |
| Go | TestSyncServiceProcess | internal/client/folder_server_test.go:286 |
| Go | TestLiveSyncTwoDesktops | internal/client/folder_server_test.go:293 |
| Go | TestServerAutoConnectAcrossRestarts | internal/client/folder_server_test.go:501 |
| Go | TestRejoinWorkingFolder | internal/client/folder_server_test.go:572 |
| Go | TestRejoinChecksCurrentServerAndDocument | internal/client/folder_server_test.go:722 |
| Go | TestFolderSpaceVaultIsPortableAndSeparate | internal/client/folder_space_test.go:29 |
| Go | TestSessionLockForgetsSuspendedKeysAndAllowsPendingEncryptedSave | internal/client/folder_space_test.go:111 |
| Go | TestCatalogWithoutAnActiveSpace | internal/client/folder_space_test.go:182 |
| Go | TestMoveWorkingCopyPreservesStorageAndHistory | internal/client/managed_space_test.go:22 |
| Go | TestNoteExportUsesNativeDestination | internal/client/note_export_test.go:18 |
| Go | TestNoteExportRequiresConsentAndRevokesSelectionOnLock | internal/client/note_export_test.go:50 |
| Go | TestReadNoteImportReadsOnlyThePickedSource | internal/client/note_import_test.go:13 |
| Go | TestReadNoteImportDiscardsSelectionWhenAppLocks | internal/client/note_import_test.go:53 |
| Go | TestNoteSessionBoundariesRevokeRememberedAccess | internal/client/note_session_test.go:11 |
| Go | TestEditorHistoryUnderFolderAndLibraryLocks | internal/client/note_session_test.go:58 |
| Go | TestPrivacyChangeReceiptBoundToExactPatchAndBaseline | internal/client/patch_receipt_test.go:10 |
| Go | TestIndependentNoteVault | internal/client/project_store_test.go:68 |
| Go | TestSessionLockForgetsKeysAndResumesOnce | internal/client/project_store_test.go:135 |
| Go | TestFailedReloadForgetsOpenSessions | internal/client/project_store_test.go:191 |
| Go | TestExternallyEditedCatalogKeepsContents | internal/client/project_store_test.go:227 |
| Go | TestMixedProtectedRecordsCannotReachStorage | internal/client/project_store_test.go:263 |
| Go | TestCredentialBlocksRequireIndividualNoteEncryption | internal/client/project_store_test.go:321 |
| Go | TestSealedMapLabelStorage | internal/client/project_store_test.go:370 |
| Go | TestOpenV047EncryptedWorkspaceAndNote | internal/client/project_store_test.go:418 |
| Go | TestPythonTerminalRevokedOnSessionLock | internal/client/python_test.go:12 |
| Go | TestSavedUnlockRequiresOptInAndCanBeRevoked | internal/client/saved_unlock_test.go:14 |
| Go | TestPendingSessionLockBlocksPasswordAndDeviceUnlock | internal/client/saved_unlock_test.go:82 |
| Go | TestSavedUnlockCanForgetConsentWithoutKeychainAccess | internal/client/saved_unlock_test.go:133 |
| Go | TestSavedUnlockRevocationSurvivesLockedStore | internal/client/saved_unlock_test.go:151 |
| Go | TestSavedUnlockAccountsAreProfileAndScopeSpecific | internal/client/saved_unlock_test.go:179 |
| Go | TestWindowsSavedNoteUnlockAcrossClients | internal/client/saved_unlock_windows_test.go:14 |
| Go | TestWindowsSavedLibraryAndFolderAccess | internal/client/saved_unlock_windows_test.go:92 |
| Go | TestServerBackupsRestoreIsolatedBeforeAndAfterProtection | internal/client/server_backups_test.go:12 |
| Go | TestServerPostQuantumPolicySurvivesRejoinAndCoversOtherProjects | internal/client/server_policy_test.go:10 |
| Go | TestEditorHistoryFollowsFolderAliasThroughProtection | internal/client/space_protection_test.go:15 |
| Go | TestDeviceUpgradeAndDisconnectedCopyRejoinAfterProtection | internal/client/space_protection_test.go:58 |
| Go | TestServerDraftDuringProjectSwitch | internal/client/sync_project_switch_test.go:8 |
| Go | TestClientSelectsAndReopensScopedProject | internal/client/sync_projects_test.go:16 |
| Go | TestClientRenamesDeletesAndKeepsOfflineCopies | internal/client/sync_projects_test.go:150 |
| Go | TestTouchIDKeyCanOpenOnlyItsNoteAndPreservesRemembering | internal/client/touch_id_test.go:11 |
| Go | TestTouchIDFolderKeyOnlyOpensTheEncryptedWorkingCopy | internal/client/touch_id_test.go:60 |
| Go | TestTouchIDCatalogKeyRoundTripRejectsPasswordChange | internal/client/touch_id_test.go:99 |
| Go | TestIndividualNotePrivacyAcrossServerHistory | internal/client/vault_server_storage_test.go:14 |
| Go | TestFolderLinkDestinations | internal/desktop/folder_test.go:11 |
| Go | TestWindowsSessionLockNotification | internal/desktop/session_lock_windows_test.go:14 |
| Go | TestSuspendedFolderResumesCurrentFileOnlyForThatFolder | internal/foldersession/session_test.go:37 |
| Go | TestSuspendedFolderRejectsReplacedOrDamagedEnvelope | internal/foldersession/session_test.go:89 |
| Go | TestForgetSuspendedRevokesKeysAndAllowsFinalSave | internal/foldersession/session_test.go:165 |
| Go | TestAutosaveDuringWindowsReader | internal/library/autosave_windows_test.go:15 |
| Go | TestLegacyPlaintextLibrariesRoundTrip | internal/library/library_test.go:67 |
| Go | TestRelease047EncryptedLibraryPatchRoundTrip | internal/library/library_test.go:102 |
| Go | TestProjectVaultTransitions | internal/library/library_test.go:149 |
| Go | TestDirectUnlockCleansInterruptedPasswordRemoval | internal/library/library_test.go:269 |
| Go | TestVaultRejectsDamageAndWrongProfile | internal/library/library_test.go:301 |
| Go | TestLargeStoredEnvelopeAndLegacyLayouts | internal/library/library_test.go:341 |
| Go | TestCatalogSameBytesAfterTimestampChange | internal/library/patch_test.go:36 |
| Go | TestCatalogPatchPreservesOrderMetadataAndExactNumbers | internal/library/patch_test.go:65 |
| Go | TestEncryptedCatalogPatchesRespectLockExternalChangesAndFullSaves | internal/library/patch_test.go:110 |
| Go | TestCatalogPatchRetryAndCompetingWriters | internal/library/patch_test.go:174 |
| Go | BenchmarkCatalogAutosave5000 | internal/library/patch_test.go:219 |
| Go | TestWriteMarkdownFolder | internal/noteexport/export_test.go:54 |
| Go | TestGenericAttachments | internal/noteexport/export_test.go:74 |
| Go | TestWriteZip | internal/noteexport/export_test.go:98 |
| Go | TestInvalidPathsLeaveNoOutput | internal/noteexport/export_test.go:141 |
| Go | TestWriteZipPreservesDestinationCreatedDuringExport | internal/noteexport/export_test.go:168 |
| Go | TestFailedImageAndCancellationLeaveNoExport | internal/noteexport/export_test.go:192 |
| Go | TestConcurrentFolderExportsDoNotClobber | internal/noteexport/export_test.go:231 |
| Go | TestSafeName | internal/noteexport/export_test.go:245 |
| Go | TestReadFolderKeepsPathsAndIgnoresAppConfiguration | internal/noteimport/import_test.go:27 |
| Go | TestReadFolderDoesNotFollowSymlinks | internal/noteimport/import_test.go:53 |
| Go | TestReadZipAcceptsExportFoldersAndData | internal/noteimport/import_test.go:109 |
| Go | TestZippedObsidianVaultKeepsVaultRelativePaths | internal/noteimport/import_test.go:137 |
| Go | TestReadZipRejectsAmbiguousOrUnsafeEntries | internal/noteimport/import_test.go:155 |
| Go | TestReadZipReportsLegacyEntryNameEncoding | internal/noteimport/import_test.go:174 |
| Go | TestReadSingleDocumentAndLimits | internal/noteimport/import_test.go:182 |
| Go | TestProtectedEditorHistoryFollowsUnlockAndSurvivesInterruptedOpen | internal/notesession/history_test.go:12 |
| Go | TestHistoryProtectFolder | internal/notesession/history_test.go:80 |
| Go | TestEditorHistoryFolderIdentityAndForgetting | internal/notesession/history_test.go:123 |
| Go | TestNoteUnlockFollowsWorkspaceAndCurrentEnvelope | internal/notesession/keys_test.go:21 |
| Go | TestNoteUnlockRechecksSessionBeforeGrantingAccess | internal/notesession/keys_test.go:89 |
| Go | TestNoteUnlockEditorDeadlineAfterClockChange | internal/notesession/keys_test.go:112 |
| Go | TestNoteUnlockDeadlineIsAbsoluteAndPreservesFinalSave | internal/notesession/keys_test.go:128 |
| Go | TestConflictPreviewLeavesEditorKeyAlone | internal/notesession/preview_test.go:10 |
| Go | TestSnapshotRoundTrip | internal/projectbackup/project_test.go:68 |
| Go | TestInterruptedRetirement | internal/projectbackup/project_test.go:145 |
| Go | TestMissingSnapshotCannotPassAsUnrelated | internal/projectbackup/project_test.go:217 |
| Go | TestNeverRetireUnexpectedFiles | internal/projectbackup/project_test.go:242 |
| Go | TestVisitValidatesWholeStream | internal/projectbackup/project_test.go:272 |
| Go | TestRestrictedRestorePaths | internal/projectbackup/project_test.go:312 |
| Go | TestInteractiveScript | internal/pythonrun/run_test.go:43 |
| Go | TestStopCollectsChildAndReleasesNextRun | internal/pythonrun/run_test.go:85 |
| Go | TestBoundedOutputAndSplitCharacters | internal/pythonrun/run_test.go:125 |
| Go | TestNoisyScriptCompletesWithASlowTerminal | internal/pythonrun/run_test.go:164 |
| Go | TestResetDuringStartup | internal/pythonrun/run_test.go:233 |
| Go | TestLinuxSavedUnlockRejectsInvalidInput | internal/savedunlock/savedunlock_linux_test.go:15 |
| Go | TestLinuxSavedUnlockRequiresLocalDesktop | internal/savedunlock/savedunlock_linux_test.go:32 |
| Go | TestLinuxIsolatedKeyring | internal/savedunlock/savedunlock_linux_test.go:53 |
| Go | TestUnsupportedCredentialStoreNeverSavesPlaintext | internal/savedunlock/savedunlock_other_test.go:10 |
| Go | TestCredentialAccountMustBeOpaque | internal/savedunlock/savedunlock_test.go:5 |
| Go | TestWindowsCredentialRoundTrip | internal/savedunlock/savedunlock_windows_test.go:13 |
| Go | TestWindowsCredentialValidation | internal/savedunlock/savedunlock_windows_test.go:52 |
| Go | TestServerDeviceLifecycle | internal/syncclient/devices_test.go:17 |
| Go | TestServerLegacyDeviceUpgrade | internal/syncclient/devices_test.go:116 |
| Go | TestInterruptedResponsesKeepIndexAndReportOffline | internal/syncclient/index_test.go:24 |
| Go | TestColdIndexAcrossResponseLimitAndRestart | internal/syncclient/index_test.go:68 |
| Go | TestUploadDistinguishesExistingRecordFromChangedSpace | internal/syncclient/index_test.go:141 |
| Go | TestSyncManifestFallbackAndScope | internal/syncclient/index_test.go:160 |
| Go | TestLegacyCatalogAndNamedScopeDowngrade | internal/syncclient/projects_test.go:15 |
| Go | TestTombstoneRecognizedOnlyForTheRequestedProject | internal/syncclient/projects_test.go:45 |
| Go | TestClientReusesFreedProjectNamesInSameSession | internal/syncclient/projects_test.go:63 |
| Go | TestProtectDoesNotUploadToOlderServer | internal/syncclient/protect_test.go:24 |
| Go | TestProtectRejectsBackupDowngradeBeforeUpload | internal/syncclient/protect_test.go:43 |
| Go | TestProtectChecksBackupPolicyAndAcknowledgement | internal/syncclient/protect_test.go:89 |
| Go | TestSyncAddressDiscovery | internal/syncclient/transport_test.go:26 |
| Go | TestPasswordThroughCloudflareTCP | internal/syncclient/transport_test.go:55 |
| Go | TestStrictOriginPolicy | internal/syncclient/transport_test.go:194 |
| Go | TestServerPolicyResolvedBeforeDiscovery | internal/syncclient/transport_test.go:258 |
| Go | TestServerPolicySelectsOnlySavedOrigins | internal/syncclient/transport_test.go:273 |
| Go | TestHybridRelayCannotMaskClassicalOrigin | internal/syncclient/transport_test.go:289 |
| Go | TestSyncServiceProcess | internal/syncclient/transport_test.go:342 |
| Go | TestBackupScheduleAndScope | internal/syncserver/backup_api_test.go:18 |
| Go | TestManagedBackupMigration | internal/syncserver/backups_test.go:41 |
| Go | TestBackupRootAndPolicy | internal/syncserver/backups_test.go:314 |
| Go | TestRestoredIdentityMustRemainPrivate | internal/syncserver/data_permissions_test.go:13 |
| Go | TestServerDataDirectoryPermissions | internal/syncserver/data_permissions_test.go:42 |
| Go | TestLegacySharedGrantsAndOldClientEnrollment | internal/syncserver/devices_test.go:16 |
| Go | TestDeviceActivityAndGrantReuse | internal/syncserver/devices_test.go:122 |
| Go | TestDeviceRevocationDuringUpload | internal/syncserver/devices_test.go:168 |
| Go | TestUploadDirectorySyncFailure | internal/syncserver/durability_test.go:14 |
| Go | TestCatalogDirectorySyncFailure | internal/syncserver/durability_test.go:56 |
| Go | TestPasswordSetupAndRotation | internal/syncserver/enrollment_test.go:18 |
| Go | TestBearerRequiresOneNonemptyCredential | internal/syncserver/enrollment_test.go:114 |
| Go | TestEnrollmentChecksPasswordPinAndSingleUseProof | internal/syncserver/enrollment_test.go:141 |
| Go | TestEnrollmentLimitsUnauthenticatedWork | internal/syncserver/enrollment_test.go:238 |
| Go | TestColdProjectDiscoveryReadsOnlyBootstrap | internal/syncserver/index_test.go:19 |
| Go | TestColdIndexKeepsItsCursorDuringPublication | internal/syncserver/index_test.go:95 |
| Go | TestIndexDeltaHTTP | internal/syncserver/index_test.go:159 |
| Go | TestProtectedRoutesRequireCredentials | internal/syncserver/projects_test.go:18 |
| Go | TestProjectCatalogAndReplication | internal/syncserver/projects_test.go:84 |
| Go | TestConcurrentProjectCreationAndRestart | internal/syncserver/projects_test.go:198 |
| Go | TestProjectRenameAndDeletionLifecycle | internal/syncserver/projects_test.go:260 |
| Go | TestProjectDeletionStopsActiveRequests | internal/syncserver/projects_test.go:415 |
| Go | TestProjectRestartFinishesRetiredDirectoryCleanup | internal/syncserver/projects_test.go:476 |
| Go | TestProtectTwoClients | internal/syncserver/protect_test.go:30 |
| Go | TestProtectionRecoveryBeforePublish | internal/syncserver/protect_test.go:298 |
| Go | TestProtectionRejectsPartialOrCleartext | internal/syncserver/protect_test.go:323 |
| Go | TestRollingRejectsLiveAliases | internal/syncserver/rotation_test.go:49 |
| Go | TestRollingScheduleAndRetention | internal/syncserver/rotation_test.go:118 |
| Go | TestRollingFailureAndRestart | internal/syncserver/rotation_test.go:242 |
| Go | TestRollingIsolationAndPurge | internal/syncserver/rotation_test.go:323 |
| Go | TestRollingNestedInventoryIsReadOnly | internal/syncserver/rotation_test.go:396 |
| Go | TestPairingAndExclusiveOwnership | internal/syncserver/server_test.go:41 |
| Go | TestOversizedIdentityIsNotSilentlyTruncated | internal/syncserver/server_test.go:77 |
| Go | TestPublicLanding | internal/syncserver/server_test.go:98 |
| Go | TestLandingOff | internal/syncserver/server_test.go:138 |
| Go | TestLandingConfiguration | internal/syncserver/server_test.go:177 |
| Go | TestServerCAS | internal/syncserver/server_test.go:197 |
| Go | TestRevisionEvents | internal/syncserver/server_test.go:347 |
| Go | TestRecoverInterruptedServerWrites | internal/syncserver/storage_recovery_test.go:12 |
| Go | TestTunnelWebRouting | internal/syncserver/tunnel_web_test.go:19 |
| Go | TestTunnelWebNativeTLS | internal/syncserver/tunnel_web_test.go:54 |
| Go | TestMatchingFoldersUsesMarkersAndProjectIdentity | internal/syncworkspace/candidates_test.go:14 |
| Go | TestLateDownloadCannotPublishInReopenedFolder | internal/syncworkspace/connection_test.go:39 |
| Go | TestConnectionPreferencePersistsAndAppliesOnlyToMatchingFolder | internal/syncworkspace/connection_test.go:96 |
| Go | TestWatchKeepsWorkingCopyReboundDuringLongPoll | internal/syncworkspace/connection_test.go:157 |
| Go | TestStrictPolicyCancelsWatchAndHidesPreviousClassicalHandshake | internal/syncworkspace/connection_test.go:235 |
| Go | TestDeviceReuseBeforeChoosingProject | internal/syncworkspace/device_lookup_test.go:12 |
| Go | TestDeviceCopiesShareOnlyThePinnedGrant | internal/syncworkspace/device_lookup_test.go:43 |
| Go | TestSyncServiceProcess | internal/syncworkspace/enrollment_test.go:69 |
| Go | TestSyncSaveDuringObjectUpload | internal/syncworkspace/enrollment_test.go:75 |
| Go | TestEncryptedSyncUploadBodies | internal/syncworkspace/enrollment_test.go:125 |
| Go | TestServerPasswordRotationWithEncryptedOfflineEdit | internal/syncworkspace/password_rotation_test.go:19 |
| Go | TestProjectDeletionPreservesReboundFolder | internal/syncworkspace/profiles_test.go:19 |
| Go | TestProtectLocalWorkspaceWithoutServer | internal/syncworkspace/protection_test.go:80 |
| Go | TestRecoverAcceptedProtectionAfterConcurrentLocalEdit | internal/syncworkspace/protection_test.go:116 |
| Go | TestProtectExistingServerWorkspaceWithOfflineEdits | internal/syncworkspace/protection_test.go:158 |
| Go | TestTicketSelectionAndRevocation | internal/syncworkspace/tickets_test.go:13 |
| Go | TestExpiredAndDiscardedTickets | internal/syncworkspace/tickets_test.go:55 |
| Go | TestReadIndependentV1Note | internal/vault/crypto_test.go:15 |
| Go | TestVaultEnvelopeHasUnambiguousFieldNames | internal/vault/crypto_test.go:34 |
| Go | TestClonedKeysOwnAndEraseTheirBytes | internal/vault/crypto_test.go:46 |
| Go | TestArchiveRecordMACPreservesLegacyIDs | internal/vault/crypto_test.go:80 |
| Go | TestCredentialBlockDiscriminatorIsScopedToNoteBody | internal/vault/note_test.go:9 |
| Go | TestSealedMapAppearanceAcceptsOnlyPublicStyles | internal/vault/note_test.go:27 |
| Go | TestCachedNoteFollowsValidatorIconPolicy | internal/vault/note_test.go:55 |
| Go | TestAutomaticLanguageHint | internal/voicetranscribe/engine_test.go:21 |
| Go | TestAudioRequiresBoundedMonoPCM | internal/voicetranscribe/engine_test.go:60 |
| Go | TestOnlyPinnedRuntimeFilesArePublished | internal/voicetranscribe/engine_test.go:77 |
| Go | TestOperationRemainsExclusiveUntilCancelledChildReleases | internal/voicetranscribe/engine_test.go:112 |
| Go | TestCancelPreviewLeavesFinalAndSetupRunning | internal/voicetranscribe/engine_test.go:131 |
| Go | TestVoiceContextBounds | internal/voicetranscribe/engine_test.go:156 |
| Go | TestLoopingDraft | internal/voicetranscribe/engine_test.go:169 |
| Go | TestWindowsVoiceFixture | internal/voicetranscribe/engine_test.go:180 |
| Go | TestVerifiedModelHandles | internal/voicetranscribe/models_windows_test.go:12 |
| Go | TestIdleModelHandlesReleased | internal/voicetranscribe/models_windows_test.go:59 |
| Go | TestStreamingPackInstallRepairAndOffline | internal/voicetranscribe/stream_assets_test.go:42 |
| Go | TestStreamingPackRequiresCompletePinnedArchive | internal/voicetranscribe/stream_assets_test.go:76 |
| Go | TestStreamingStatusAndLoadDetectSameSizeChange | internal/voicetranscribe/stream_assets_test.go:91 |
| Go | TestStreamingReleaseAssets | internal/voicetranscribe/stream_assets_test.go:127 |
| Go | TestStreamModelPathUsesWindowsFileCodePage | internal/voicetranscribe/stream_native_windows_amd64_test.go:10 |
| Go | TestStreamKeepsOnlyModelBetweenRecordings | internal/voicetranscribe/stream_test.go:42 |
| Go | TestStreamCancelDuringLoad | internal/voicetranscribe/stream_test.go:86 |
| Go | TestStreamIdleModelExpires | internal/voicetranscribe/stream_test.go:107 |
| Go | TestStreamRevocationSuppressesInFlightResult | internal/voicetranscribe/stream_test.go:124 |
| Go | TestNativeMergeUsesSelectedVersionsAndRepairsReferences | internal/workspacemerge/merge_test.go:39 |
| Go | TestNativeMergeNormalizesConcurrentGridSeatsAndSealedRoutes | internal/workspacemerge/merge_test.go:76 |
| Go | TestNativeMergeMetadataFieldsAndNoteDrift | internal/workspacemerge/merge_test.go:107 |
| Go | TestRestyledEncryptedNoteMergesWithRemoteCiphertext | internal/workspacemerge/merge_test.go:140 |
| Go | TestGroupMovesKeepCoordinatesTogether | internal/workspacemerge/merge_test.go:156 |
| Go | TestEncryptedMapLabelMergesIndependently | internal/workspacemerge/merge_test.go:174 |
| Go | TestMergePatchPreservesNullAndUnknownFields | internal/workspacemerge/merge_test.go:205 |
| Go | TestConcurrentFirstMapDrawingsMergePerStroke | internal/workspacemerge/merge_test.go:218 |
| Go | TestFolderFrameMoveMergesWithIndependentPythonEdit | internal/workspacemerge/merge_test.go:232 |
| Go | TestEditedFieldsPreserveUnknownDataAndRejectInvalidBoundaries | internal/workspacestore/catalog_patch_test.go:32 |
| Go | TestFolderAndLibraryPatchHaveSameRecordSemantics | internal/workspacestore/catalog_patch_test.go:58 |
| Go | TestMapInkPatchesOnLegacyWorkspace | internal/workspacestore/catalog_patch_test.go:73 |
| Go | TestCatalogClearIndexWipesRetiredNoteBytes | internal/workspacestore/catalog_patch_test.go:87 |
| Go | TestUpgradeLegacyAndCanonicalOnlyClone | internal/workspacestore/history_test.go:107 |
| Go | TestSpaceReplicaNeverTrustsDamagedObject | internal/workspacestore/history_test.go:163 |
| Go | TestReplicaDeletionPreservesForeignFiles | internal/workspacestore/history_test.go:187 |
| Go | TestFailedRevisionWritePreservesCursorAndCanRetry | internal/workspacestore/history_test.go:214 |
| Go | TestReopenWaitsForSavedLocalRevision | internal/workspacestore/history_test.go:257 |
| Go | TestTwoCanonicalCopiesCanMergeWithoutOlderHistory | internal/workspacestore/history_test.go:295 |
| Go | TestPeriodicScanWithPreservedDirectoryTimestamp | internal/workspacestore/history_test.go:306 |
| Go | TestSaveRepairsMissingCachedObject | internal/workspacestore/history_test.go:338 |
| Go | TestReplicaDeletionRetainsMainOnArchiveFailure | internal/workspacestore/history_test.go:381 |
| Go | TestArchivedV050History | internal/workspacestore/history_test.go:406 |
| Go | TestNativeMergeWireVolume | internal/workspacestore/merge_test.go:14 |
| Go | TestDownloadFolderDoesNotIgnoreUserFiles | internal/workspacestore/move_test.go:12 |
| Go | TestMoveWaitsForMissingCloudHistory | internal/workspacestore/move_test.go:39 |
| Go | TestFolderPatchKeepsLocalHeadAndRetriesExactPayload | internal/workspacestore/patch_test.go:12 |
| Go | TestProtectionPreservesCompleteHistory | internal/workspacestore/protection_test.go:53 |
| Go | TestAdoptProtectionPreservesOfflineBranch | internal/workspacestore/protection_test.go:155 |
| Go | TestProtectionRejectsPartialOrDamagedArchives | internal/workspacestore/protection_test.go:192 |
| Go | TestResumeProtectionAfterLostResponse | internal/workspacestore/protection_test.go:247 |
| Go | TestRetryProtectionCleanupOnlyWithCompleteGraph | internal/workspacestore/protection_test.go:272 |
| Go | TestCatalogReplacementExcludesInPlaceWriter | internal/workspacestore/publish_windows_test.go:14 |
| Go | TestRestoreServerBackupForksLatestHistory | internal/workspacestore/restore_test.go:100 |
| Go | TestRestoreServerBackupRetainsBothConflictingBranches | internal/workspacestore/restore_test.go:176 |
| Go | TestRestoreServerBackupRejectsCorruptOrUnrelated | internal/workspacestore/restore_test.go:202 |
| Go | TestRestoreBootstrapWithoutHistory | internal/workspacestore/restore_test.go:255 |
| Go | TestRestoreScratchSealed | internal/workspacestore/restore_test.go:265 |
| Go | TestRestoreCancelledAfterDownload | internal/workspacestore/restore_test.go:302 |
| Go | TestValidationChecksEveryNotesField | internal/workspacestore/space_test.go:15 |
| Go | TestFolderSpaceConflictAndDeletion | internal/workspacestore/space_test.go:30 |
| Go | TestFolderSpaceCreationDoesNotClobber | internal/workspacestore/space_test.go:104 |
| Go | TestConcurrentFolderUpdatesKeepAWholeRevision | internal/workspacestore/space_test.go:149 |
| JS | external read-only grant reads a committed draft and only its own task list | tests/agent-session.test.mjs:49 |
| JS | pages keep a consistent committed snapshot across edits and whole Unicode scalars at the split | tests/agent-session.test.mjs:77 |
| JS | sealed or missing roots cannot acquire a grant or block starting the next valid session | tests/agent-session.test.mjs:95 |
| JS | write grant persists task creation and completion in request order; blocked access writes nothing | tests/agent-session.test.mjs:106 |
| JS | task responses recheck child protection after persistence and page through the visible results | tests/agent-session.test.mjs:124 |
| JS | locking or switching same-ID folder while a draft is flushing prevents a queued response and mutation | tests/agent-session.test.mjs:142 |
| JS | an already paired client needs a fresh grant and navigating to another note does not change it | tests/agent-session.test.mjs:171 |
| JS | a helper can call before the grant response reaches the UI | tests/agent-session.test.mjs:193 |
| JS | a new share waits for an in-flight revoked grant to close | tests/agent-session.test.mjs:203 |
| JS | completed ACP session closes its grant; resuming requires an explicit choice and matching rights, folder and profile | tests/agent-session.test.mjs:219 |
| JS | task creation is atomic, linked and idempotent across restart, and leaves the source untouched | tests/agent-tasks.test.mjs:25 |
| JS | updates use scoped keys and do not overwrite task note content or links | tests/agent-tasks.test.mjs:49 |
| JS | weighted area progress rolls up once, responds to new work and excludes cancelled tasks | tests/agent-tasks.test.mjs:76 |
| JS | new tasks cannot displace notes in a full grid, and live indicators are session-local | tests/agent-tasks.test.mjs:91 |
| JS | task pages stay bounded after user edits and reject malformed or sealed metadata | tests/agent-tasks.test.mjs:106 |
| JS | concurrent changes to the source text and progress on a linked task merge on reload | tests/agent-tasks.test.mjs:126 |
| JS | copying an unlocked note for AI omits every field of credential entries | tests/ai-note-export.test.mjs:5 |
| JS | formatted text, nested task states, links and original code are copied in document order | tests/ai-note-export.test.mjs:15 |
| JS | sparse tables keep formulas, values across drawings, charts, and header coordinates | tests/ai-note-export.test.mjs:32 |
| JS | canvas geometry, arrows, rich text, images and legacy freehand drawings survive text-only paste | tests/ai-note-export.test.mjs:48 |
| JS | data notes use the entire source with original line endings and no workspace lookups | tests/ai-note-export.test.mjs:69 |
| JS | sealed placeholders are rejected before reading other properties or using a clipboard | tests/ai-note-export.test.mjs:77 |
| JS | rich paste includes embedded raster images and escapes note text; native fallback contains no binary | tests/ai-note-export.test.mjs:83 |
| JS | changing grid pitch or switching to a track preserves nearest-seat order at edges and around holes | tests/area-grid.test.mjs:15 |
| JS | batch placement keeps the lead under the pointer, skips occupied seats, and is all-or-nothing | tests/area-grid.test.mjs:36 |
| JS | resizing preserves row and column, moving the whole grid translates members, undo checks collisions | tests/area-grid.test.mjs:54 |
| JS | deletion, file repair, and undo never reserve one seat twice or discard overflow notes | tests/area-grid.test.mjs:76 |
| JS | dropping a group at the last seat of a 100 by 100 grid keeps the other notes nearby | tests/area-grid.test.mjs:99 |
| JS | repair of sibling grids reserves each free parent seat once, in file order | tests/area-grid.test.mjs:108 |
| JS | bulk undo keeps current occupants and saved parent seats ahead of overflow | tests/area-grid.test.mjs:122 |
| JS | a group already in a grid translates around the grabbed note without flattening its layout | tests/area-grid.test.mjs:142 |
| JS | swapping occupied seats in a full grid previews and moves both notes in one undo step | tests/area-grid.test.mjs:151 |
| JS | an external note on an occupied seat follows the actual horizontal and vertical pitches | tests/area-grid.test.mjs:162 |
| JS | opening a legacy grid keeps its pitch; choosing a new spacing moves even locked notes and survives reopening | tests/area-grid.test.mjs:170 |
| JS | moving a locked note out restores the map placement over the old encrypted seat | tests/area-grid.test.mjs:198 |
| JS | initially interleaved branches slide their mobile notes around three fixed pins | tests/area-physics.test.mjs:28 |
| JS | a nested folder moves with its free branch and stationary grid seats keep their coordinates | tests/area-physics.test.mjs:50 |
| JS | coincident empty sibling anchors resolve without mutating saved positions or jumping on rerender | tests/area-physics.test.mjs:63 |
| JS | editing an empty grid wakes area contacts even when every note is unchanged | tests/area-physics.test.mjs:75 |
| JS | empty legacy import branches vanish from the presentation; pending targets, nested grids and ancestors stay | tests/area-visibility.test.mjs:15 |
| JS | both a nested placeholder and its parent remember their first occupant across a library save | tests/area-visibility.test.mjs:28 |
| JS | moving the last member hides its complete branch; undo also re-arms the previously empty destination | tests/area-visibility.test.mjs:42 |
| JS | a concurrent new note from an offline client reveals its original path after the last local member leaves | tests/area-visibility.test.mjs:59 |
| JS | undo never re-arms a temporary drop target containing a note added on another computer | tests/area-visibility.test.mjs:71 |
| JS | unnamed grids and stage tracks keep empty names through saving, navigation and undo | tests/areas.test.mjs:14 |
| JS | load flat areas, orphans and cycles as a connected forest without losing notes | tests/areas.test.mjs:34 |
| JS | create areas and move a whole branch, disallowing invalid and cyclic destinations | tests/areas.test.mjs:51 |
| JS | folder removal promotes contents, including restoration of a deleted note, while preserving links and ciphertext | tests/areas.test.mjs:67 |
| JS | folder filters search descendants and keep unfiled or unrelated notes separate | tests/areas.test.mjs:96 |
| JS | folder targets survive board saves while Excalidraw receives only the folder name | tests/board-format.test.mjs:22 |
| JS | theme ink preserves document colors and keeps a caption legible over a dark fill | tests/board-format.test.mjs:40 |
| JS | canvas text areas keep editable note blocks and publish a portable scene fallback | tests/board-format.test.mjs:59 |
| JS | canvas task markers survive scene exchange while the searchable text stays unchanged | tests/board-format.test.mjs:85 |
| JS | text area background and border survive saving and scene exchange independently | tests/board-format.test.mjs:102 |
| JS | shape captions stay searchable and round-trip as bound text in Excalidraw | tests/board-format.test.mjs:120 |
| JS | curved and angular connector knots survive scene export, including external point edits | tests/board-format.test.mjs:145 |
| JS | deleting scattered rows rewrites sparse cells, reversed ranges, headers and charts | tests/board-format.test.mjs:170 |
| JS | deleting columns compacts data; deleting every column leaves a fresh empty column | tests/board-format.test.mjs:204 |
| JS | inserting an axis moves values, headers, bound charts and qualified range endpoints together | tests/board-format.test.mjs:232 |
| JS | inline formula chains use the origin block for duplicate legacy names and IDs | tests/board-format.test.mjs:262 |
| JS | nested groups, locks, handwritten labels and a bound bend survive file exchange | tests/board-format.test.mjs:289 |
| JS | a pen stroke retains its pressure profile and a historic constant-width stroke retains its appearance | tests/board-format.test.mjs:317 |
| JS | a corner binding imported from absolute proportions still identifies the rounded corner | tests/board-format.test.mjs:338 |
| JS | table and chart exchange retains formulas and source identity | tests/board-format.test.mjs:351 |
| JS | duplicating two linked tables and their chart makes an independent copy | tests/board-format.test.mjs:384 |
| JS | imported tables reuse gaps in numbering and resolve Unicode-equivalent names | tests/board-format.test.mjs:408 |
| JS | canvas search reads visible document fields and formula sources, including legacy numeric cells | tests/canvas-note-find.test.mjs:5 |
| JS | canvas replacement preserves formatting, immovable objects, private blocks and table contents | tests/canvas-note-find.test.mjs:21 |
| JS | one map stroke autosaves independently, including erasing while a write is in flight | tests/catalog-records.test.mjs:11 |
| JS | undoing a bulk erasure in flight persists only restored strokes and their paint order | tests/catalog-records.test.mjs:27 |
| JS | editing one title neither reads nor transfers another note or plugin | tests/catalog-records.test.mjs:44 |
| JS | one title edit in 5,000 one-KiB notes transfers only the changed field | tests/catalog-records.test.mjs:61 |
| JS | a million-line data note sends only the edited text and uses the acknowledged baseline | tests/catalog-records.test.mjs:77 |
| JS | an acknowledged immutable snapshot preserves edits made while saving and failed prepares do not advance the baseline | tests/catalog-records.test.mjs:103 |
| JS | extension text on an area remains an ordinary field | tests/catalog-records.test.mjs:119 |
| JS | structural changes preserve record order, folder link privacy and legacy format versions | tests/catalog-records.test.mjs:126 |
| JS | the initial comparison picks up legacy defaults and privacy normalization on load | tests/catalog-records.test.mjs:143 |
| JS | adding a workspace preserves edits made before the new entry is acknowledged | tests/catalog-records.test.mjs:157 |
| JS | merge acknowledgements advance the disk baseline without swallowing later editor input | tests/catalog-records.test.mjs:167 |
| JS | HTML block boundaries stay editable independently; BR and plain-text line breaks stay soft | tests/clipboard-runs.test.mjs:16 |
| JS | pasting one styled word ignores indentation around its paragraph | tests/clipboard-runs.test.mjs:27 |
| JS | block wrappers separate paragraphs once; explicit blank paragraphs and breaks survive | tests/clipboard-runs.test.mjs:33 |
| JS | normal HTML whitespace collapses between spans and preformatted indentation stays literal | tests/clipboard-runs.test.mjs:43 |
| JS | the plain representation restores selected spacing without unformatting its words | tests/clipboard-runs.test.mjs:51 |
| JS | clipboard markup for scripts, page metadata and hidden content never becomes rich text | tests/clipboard-runs.test.mjs:60 |
| JS | code indentation preserves selected text and leaves the next unselected line alone | tests/code-block.test.mjs:5 |
| JS | outdenting handles mixed tabs and spaces even when the selection ends in the indentation | tests/code-block.test.mjs:14 |
| JS | JSON formatting preserves number lexemes, duplicate keys, escape spelling and key order | tests/code-block.test.mjs:23 |
| JS | invalid JSON stays verbatim and reports a 1-based location across CRLF and Unicode | tests/code-block.test.mjs:44 |
| JS | deep JSON can be formatted without recursion or unbounded indentation growth | tests/code-block.test.mjs:57 |
| JS | JSON syntax differentiates keys, string values, numbers and literals without altering text | tests/code-block.test.mjs:65 |
| JS | script language aliases and conservative detection feed a lossless offline highlight | tests/code-block.test.mjs:77 |
| JS | conflict previews align unchanged paragraphs after an insertion and quick entries by identity | tests/conflict-diff.test.mjs:5 |
| JS | separate edits keep the matching text in between unmarked and preserve emoji boundaries | tests/conflict-diff.test.mjs:14 |
| JS | distant edits in a large report leave the shared pages unmarked | tests/conflict-diff.test.mjs:24 |
| JS | midpoint bend interpolates the dragged position and has a continuous tangent | tests/connector-path.test.mjs:9 |
| JS | corner knots stay sharp beside curves, legacy polylines stay straight | tests/connector-path.test.mjs:20 |
| JS | tangent-oriented arrowheads survive coincident anchors and rotation | tests/connector-path.test.mjs:33 |
| JS | fit bounds include curved excursions beyond the editable knots | tests/connector-path.test.mjs:53 |
| JS | area names follow the actual compressed rim and switch sides when a neighbour occupies the label | tests/contour-label.test.mjs:6 |
| JS | while aiming a drop, a folder name follows the original rim and avoids the original neighbouring rim | tests/contour-label.test.mjs:16 |
| JS | moving a note reuses its measured title and renaming it refreshes the displayed text | tests/contour-label.test.mjs:29 |
| JS | sealed notes on the map measure and paint their title only while it is revealed | tests/contour-label.test.mjs:40 |
| JS | data editor restores both native history branches and selection after a JSON round trip | tests/data-editor-history.test.mjs:23 |
| JS | independent peer ranges survive local undo, redo and a second close | tests/data-editor-history.test.mjs:37 |
| JS | an overlapping peer replacement invalidates just the unsafe suffix of older history | tests/data-editor-history.test.mjs:45 |
| JS | sorts, imports and earlier undo/redo restore the exact mixed line endings | tests/data-editor-history.test.mjs:55 |
| JS | a different line ending convention from the peer stays intact | tests/data-editor-history.test.mjs:67 |
| JS | title and body operations undo and redo in their original order after reopening | tests/data-editor-history.test.mjs:73 |
| JS | a newer title from a peer survives undo and redo of the data rows | tests/data-editor-history.test.mjs:85 |
| JS | redo restores a later title after undoing local data beside a peer change | tests/data-editor-history.test.mjs:92 |
| JS | a peer deleting one of two identical lines never undoes the surviving line | tests/data-editor-history.test.mjs:103 |
| JS | a peer inserting repeated letters invalidates ambiguous redo and preserves unrelated undo | tests/data-editor-history.test.mjs:109 |
| JS | a peer replacement of an emoji treats both UTF-16 units as one changed region | tests/data-editor-history.test.mjs:117 |
| JS | a large table replacement preserves split CRLF, long fields and undo in the original document | tests/data-line-endings.test.mjs:14 |
| JS | a cancelled import or transform cannot build a replacement document | tests/data-line-endings.test.mjs:30 |
| JS | a cancellation during a large build discards its partial line tree | tests/data-line-endings.test.mjs:35 |
| JS | table history restores mixed quotes and separators after dropping duplicate records | tests/data-line-endings.test.mjs:43 |
| JS | mixed line endings survive edits, undo groups and redo | tests/data-line-endings.test.mjs:54 |
| JS | clearing a mixed-EOL line preserves its physical line on save and reload | tests/data-line-endings.test.mjs:66 |
| JS | inserting mixed-EOL text into Windows text preserves all separators | tests/data-line-endings.test.mjs:77 |
| JS | search maps raw UTF-16 offsets to CodeMirror positions across line endings | tests/data-line-endings.test.mjs:87 |
| JS | a Python script is stored as a data note and keeps its folder and source | tests/data-note.test.mjs:9 |
| JS | data notes retain their exact text, search past the preview and keep map excerpts short | tests/data-note.test.mjs:22 |
| JS | sealed placeholders reject data content and language, including an empty document | tests/data-note.test.mjs:38 |
| JS | conflicting data beyond identical previews can be recovered from either revision | tests/data-note.test.mjs:47 |
| JS | line sort uses the chosen locale, orders numeric fragments naturally and preserves equal keys | tests/data-transform.test.mjs:6 |
| JS | deduplication keeps first occurrences, including significant spaces and empty records | tests/data-transform.test.mjs:13 |
| JS | trimming and filtering support mixed line endings and do not invent a trailing line | tests/data-transform.test.mjs:20 |
| JS | an already-aborted operation does not need to start a worker | tests/data-transform.test.mjs:31 |
| JS | mixed-EOL transforms keep empty records when a CR would otherwise join an LF | tests/data-transform.test.mjs:35 |
| JS | an unresponsive worker can be replaced before sending document contents | tests/data-transform.test.mjs:41 |
| JS | large numbered columns agree with stable locale sort, including fallback for text or long IDs | tests/data-transform.test.mjs:66 |
| JS | quoted fields, multiline records, escaped quotes and ragged rows have raw UTF-16 ranges | tests/delimited-engine.test.mjs:8 |
| JS | empty documents, blank records, trailing fields and malformed quotes remain distinct | tests/delimited-engine.test.mjs:26 |
| JS | cell patches materialize only missing delimiters and keep offsets valid for later edits, sort and dedupe | tests/delimited-engine.test.mjs:36 |
| JS | clearing the final field keeps a record, and changing a truncated preview reads the complete field | tests/delimited-engine.test.mjs:63 |
| JS | sort keeps header, original quoting, ties and trailing newline while using numeric column values | tests/delimited-engine.test.mjs:75 |
| JS | deduplication compares exact decoded tuples, keeps first occurrence and ignores header | tests/delimited-engine.test.mjs:85 |
| JS | signed, decimal and exponent numbers sort exactly, with empty or missing values last | tests/delimited-engine.test.mjs:98 |
| JS | whole-row comparison decodes quoting and treats absent cells like trailing empty cells | tests/delimited-engine.test.mjs:109 |
| JS | cell previews are bounded after decoding escaped quotes even inside a large field | tests/delimited-engine.test.mjs:118 |
| JS | a blank final row and a CR/LF pair cannot silently disappear during serialization | tests/delimited-engine.test.mjs:125 |
| JS | natural order uses stable locale ranks for category columns and exact distinct text keys | tests/delimited-engine.test.mjs:135 |
| JS | table view detects the separator outside quoted and multiline fields | tests/delimited-format.test.mjs:5 |
| JS | table view asks for a delimiter when the sample cannot distinguish one | tests/delimited-format.test.mjs:10 |
| JS | format suggestion uses only complete records at the sample boundary | tests/delimited-format.test.mjs:16 |
| JS | reopened note undoes and redoes local steps against a newer independent paragraph | tests/editor-history.test.mjs:10 |
| JS | independent simple text edits in the same paragraph keep peer content on either side | tests/editor-history.test.mjs:20 |
| JS | edits to different lines in a code block keep the peer line | tests/editor-history.test.mjs:28 |
| JS | undo and redo stop at overlapping edits, including a peer that already undid the local change | tests/editor-history.test.mjs:37 |
| JS | a peer can insert a distinct row ahead of the locally edited row | tests/editor-history.test.mjs:46 |
| JS | the next keystroke after undo cannot replace a peer paragraph via a stale selection | tests/editor-history.test.mjs:54 |
| JS | equal row counts cannot disguise a deletion plus an insertion around duplicate paragraphs | tests/editor-history.test.mjs:63 |
| JS | formatting and relations received from peers survive unrelated undo and redo | tests/editor-history.test.mjs:70 |
| JS | an undo cannot resurrect links to removed notes or move a note into an unavailable grid slot | tests/editor-history.test.mjs:90 |
| JS | reopened canvas keeps other changed objects and external title | tests/editor-history.test.mjs:101 |
| JS | discard a stale area placement if a peer moved the note to another point | tests/editor-history.test.mjs:118 |
| JS | canvas link undo preserves a peer’s drawing and location, and stops on a conflicting link edit | tests/editor-history.test.mjs:125 |
| JS | editor save feedback follows acknowledged writes and keeps ordinary autosaves quiet | tests/editor-save-status.test.mjs:5 |
| JS | text moves at every paragraph boundary match one cut and one insertion | tests/editor-text-range.test.mjs:10 |
| JS | moving across list items preserves links, task state, rich runs and unrelated blocks | tests/editor-text-range.test.mjs:26 |
| JS | commands and permissions are optional and survive a round trip | tests/extension-manifest.test.mjs:12 |
| JS | command declarations reject duplicates, malformed entries and oversized menus | tests/extension-manifest.test.mjs:22 |
| JS | permission names must be supported, explicit and unique | tests/extension-manifest.test.mjs:34 |
| JS | note-type filters preserve untyped text notes and only apply to note commands | tests/extension-manifest.test.mjs:42 |
| JS | the meeting follow-up example runs as a view and submits one scoped append per click | tests/extension-manifest.test.mjs:56 |
| JS | create writes a normal note at the host position and persists literal text and tags | tests/extension-notes.test.mjs:6 |
| JS | append preserves structured content, indexed tags, styling, media weight, and relationships | tests/extension-notes.test.mjs:26 |
| JS | append materializes legacy text and replaces a pristine empty paragraph | tests/extension-notes.test.mjs:49 |
| JS | reading exports only the selected text, full data document or canvas summary | tests/extension-notes.test.mjs:64 |
| JS | current host selection controls access and sealed notes stay inaccessible | tests/extension-notes.test.mjs:80 |
| JS | invalid or oversized inputs leave the workspace untouched | tests/extension-notes.test.mjs:95 |
| JS | extensions can identify a data note without reading its document | tests/extensions.test.mjs:8 |
| JS | extensions receive only public note metadata and links to unprotected notes | tests/extensions.test.mjs:16 |
| JS | views and language packs share the installer and have separate catalog records | tests/extensions.test.mjs:44 |
| JS | installation rejects duplicate IDs, canonical locale tags and built-in language overrides | tests/extensions.test.mjs:60 |
| JS | opening a library with a newer permission preserves the manifest and all readable records | tests/extensions.test.mjs:67 |
| JS | a third interface language reaches views and uses the English sample map | tests/extensions.test.mjs:76 |
| JS | compact a migrated import in numeric name order, directories first, as one undoable change | tests/folder-arrange.test.mjs:23 |
| JS | a folder containing only child folder icons also supports arrangement and undo | tests/folder-arrange.test.mjs:47 |
| JS | legacy records without stored coordinates return to their displayed positions | tests/folder-arrange.test.mjs:58 |
| JS | leave pins, grouped notes, seats, drawings and grids fixed with room for captions | tests/folder-arrange.test.mjs:73 |
| JS | a conflicting change to a moved note or child prevents partial undo | tests/folder-arrange.test.mjs:105 |
| JS | legacy imports without independent folder maps retain contour arrangement and undo | tests/folder-arrange.test.mjs:122 |
| JS | opening a legacy folder separates overlapping list entries once without moving a frame or pin | tests/folder-layout.test.mjs:6 |
| JS | repair a stack created after migration, preserve pins, groups and the rest of the layout, undo as one action | tests/folder-layout.test.mjs:21 |
| JS | legacy contours become nested folders with stable IDs, including empty contours | tests/folder-migration.test.mjs:26 |
| JS | move and undo a folder, a grid and loose map items without changing their membership | tests/folder-migration.test.mjs:41 |
| JS | deleting selected folders promotes notes, drawings and surviving nested folders | tests/folder-migration.test.mjs:64 |
| JS | folder views persist by space and folder ID only, independent of title or note data | tests/folder-preferences.test.mjs:24 |
| JS | unreadable preferences or disabled storage do not prevent changing the current view | tests/folder-preferences.test.mjs:48 |
| JS | the preference cache bounds deleted or long-forgotten folder entries | tests/folder-preferences.test.mjs:67 |
| JS | tiles sort by visible names or recent changes, keeping folders first and source order intact | tests/folder-preferences.test.mjs:76 |
| JS | the function catalog lists each operation once and matches the current argument separator | tests/formula-completion.test.mjs:22 |
| JS | language packs translate formula help while function names remain valid spreadsheet tokens | tests/formula-completion.test.mjs:31 |
| JS | catalog insertion wraps values and selections, and keeps surrounding formula syntax | tests/formula-completion.test.mjs:41 |
| JS | every displayed English or Russian function is supported by the evaluator | tests/formula-completion.test.mjs:59 |
| JS | only function names starting an expression can be completed | tests/formula-completion.test.mjs:75 |
| JS | completion replaces the entire identifier and preserves existing arguments and surroundings | tests/formula-completion.test.mjs:87 |
| JS | the syntax hint follows the innermost function and existing argument notation | tests/formula-completion.test.mjs:95 |
| JS | typing over a paired closing parenthesis leaves necessary new parentheses available | tests/formula-completion.test.mjs:105 |
| JS | the saved language activates after unlock and removal persists an English fallback | tests/i18n.test.mjs:25 |
| JS | importing leaves the original preference in place and placeholders preserve user input verbatim | tests/i18n.test.mjs:46 |
| JS | language packs accept data-only manifests and standalone string dictionaries | tests/i18n.test.mjs:61 |
| JS | per-user activity renews the deadline while background events leave it intact | tests/idle-lock.test.mjs:28 |
| JS | sleep or a delayed timer locks before accepting further input | tests/idle-lock.test.mjs:44 |
| JS | session-only, public content, changing the policy and teardown cancel outdated timers | tests/idle-lock.test.mjs:59 |
| JS | old libraries default to session-only and large timers use a supported scheduling delay | tests/idle-lock.test.mjs:75 |
| JS | a timed note keeps its deadline through typing, sleep and clock rollback | tests/idle-lock.test.mjs:88 |
| JS | opening after a note deadline locks immediately and closing early cancels its timer | tests/idle-lock.test.mjs:102 |
| JS | macOS reads native microphone data without using WebKit mediaDevices | tests/macos-voice-source.test.mjs:18 |
| JS | macOS cancellation while authorizing never activates the microphone | tests/macos-voice-source.test.mjs:47 |
| JS | macOS cancellation while starting releases a late native session | tests/macos-voice-source.test.mjs:61 |
| JS | Stop delivers the in-flight poll before the native microphone tail exactly once | tests/macos-voice-source.test.mjs:79 |
| JS | cancelling while the microphone drains discards the tail | tests/macos-voice-source.test.mjs:101 |
| JS | switching or leaving immediately saves the last pan and zoom for that space | tests/map-camera-memory.test.mjs:20 |
| JS | an unusable preference falls back to the initial view and deleted spaces stay forgotten | tests/map-camera-memory.test.mjs:42 |
| JS | an ordinary map click can select ink behind notes without stealing note clicks or a marquee | tests/map-contours.test.mjs:35 |
| JS | marquee and modifier clicks select ink and notes, and a saved group toggles as a unit | tests/map-contours.test.mjs:50 |
| JS | the first drag on a grouped frame previews notes, commits once and cancels without publishing intermediate positions | tests/map-contours.test.mjs:74 |
| JS | groups stay aligned against link attraction and folder pressure until the last companion is removed | tests/map-contours.test.mjs:102 |
| JS | free layout freezes the current frame, new data and overlapping notes until automatic layout resumes | tests/map-contours.test.mjs:115 |
| JS | free placement can leave a full destination and release a seated group at exact offsets | tests/map-contours.test.mjs:139 |
| JS | free layout previews, commits and undoes a group drop into a nested grid | tests/map-contours.test.mjs:165 |
| JS | a free layout drag onto another folder requests that destination and the exact position of a pinned note | tests/map-contours.test.mjs:192 |
| JS | a free layout drop can still reach a grid underneath a deeper freeform area | tests/map-contours.test.mjs:204 |
| JS | libraries share free layout between spaces, preserve the links preference and default older saves to automatic layout | tests/map-contours.test.mjs:213 |
| JS | moving 512 of 3072 linked notes across branches and undoing matches a fresh map | tests/map-contours.test.mjs:231 |
| JS | zoom reuses settled nested outlines and a new simulation step updates them | tests/map-contours.test.mjs:257 |
| JS | position-only changes keep existing link forces and local tag groups | tests/map-contours.test.mjs:270 |
| JS | a free contour stays round; only the contact side yields, keeping contents inside | tests/map-contours.test.mjs:280 |
| JS | unmoved compressed contours reuse their boundary while a neighbour can reshape a new one | tests/map-contours.test.mjs:305 |
| JS | asymmetric folders share one seam and keep their full gap at its shoulders | tests/map-contours.test.mjs:327 |
| JS | an oblique seam separates a fixed diagonal row from another anchored folder | tests/map-contours.test.mjs:335 |
| JS | a narrow grid inside a normal folder lends its width only to horizontal contact | tests/map-contours.test.mjs:346 |
| JS | the contour follows the moving note until an open-map drop removes it from its area | tests/map-contours.test.mjs:354 |
| JS | a dragged selection carries the child and parent outlines and cancellation restores both | tests/map-contours.test.mjs:372 |
| JS | a distant open-map drop releases notes from a nested area and undo restores their membership and positions | tests/map-contours.test.mjs:398 |
| JS | a source outline following the pointer does not intercept a drop into its sibling | tests/map-contours.test.mjs:426 |
| JS | an unselected group follows its moving members while a linked note is held elsewhere | tests/map-contours.test.mjs:442 |
| JS | drag targets use a frozen contour; the leaf and its exposed parent rim are separately addressable | tests/map-contours.test.mjs:458 |
| JS | repositioning within the current contour records both positions and accepts an immediate undo | tests/map-contours.test.mjs:478 |
| JS | seat preview matches the grabbed-note order and a full destination restores the group | tests/map-contours.test.mjs:492 |
| JS | a seat resists links, previews the free drop, and returns on Escape or undo | tests/map-contours.test.mjs:512 |
| JS | looking up a grid seat follows swaps and releases after partial map updates | tests/map-contours.test.mjs:538 |
| JS | seat preview uses the final centre and size, and leaving the grid restores the free size | tests/map-contours.test.mjs:554 |
| JS | dragging a mixed selection out of a seat preserves its offsets and undoes the group in one step | tests/map-contours.test.mjs:570 |
| JS | dragging across a full grid previews both ends of each swap and commits only the last one | tests/map-contours.test.mjs:586 |
| JS | a pinned source carries its group only over an explicit map destination | tests/map-contours.test.mjs:614 |
| JS | dragging the grid title previews the origin and occupied seats together | tests/map-contours.test.mjs:632 |
| JS | grid corner changes spacing around the first seat, cancelling and committing one whole gesture | tests/map-contours.test.mjs:646 |
| JS | wide 100×100 grids fit into the map and start at a readable magnification | tests/map-contours.test.mjs:678 |
| JS | context menu targets the seated note’s own grid, or the deepest empty grid under the pointer | tests/map-contours.test.mjs:689 |
| JS | empty folders have their own landing targets and a sibling can be placed beside them | tests/map-contours.test.mjs:704 |
| JS | a drag reuses one stationary run in painter order and releases its surface on cancel | tests/map-drag-paint.test.mjs:13 |
| JS | unequal bubbles in one free area settle in place ' + (linked ? 'with' : 'without') + ' a link | tests/map-drift.test.mjs:41 |
| JS | an unequal pair can settle around its new location after a manual group move | tests/map-drift.test.mjs:60 |
| JS | only explicit map folders fold their branches and persist while empty | tests/map-folders.test.mjs:10 |
| JS | a frame carries notes, a Python script, a caption and their relative positions through nested maps | tests/map-folders.test.mjs:32 |
| JS | a peer-edited group or moved item rejects the entire undo; content-only edits survive | tests/map-folders.test.mjs:58 |
| JS | a synced move retains independent script, caption and stroke style edits | tests/map-folders.test.mjs:75 |
| JS | import undo keeps a folder that since acquired a drawing | tests/map-folders.test.mjs:95 |
| JS | moving an ungrouped note within a folder or after passive physics can be undone | tests/map-folders.test.mjs:103 |
| JS | a legacy note without saved coordinates can enter a folder and return to its displayed position | tests/map-folders.test.mjs:114 |
| JS | ink-only moves update the folder, mark a freeform area occupied, and undo | tests/map-folders.test.mjs:129 |
| JS | invalid targets, stale members, infinite coordinates and occupied grid rules are atomic | tests/map-folders.test.mjs:141 |
| JS | reparenting a whole branch checks both notes and artwork | tests/map-folders.test.mjs:162 |
| JS | deleting a folder from either menu or tree promotes its entire frame and undo restores it | tests/map-folders.test.mjs:170 |
| JS | undoing a folder drag restores both hierarchy and anchor, respecting subsequent peer edits | tests/map-folders.test.mjs:188 |
| JS | a mixed group moves with one delta, persists across reload, and undoes as a unit without touching content | tests/map-groups.test.mjs:16 |
| JS | regroup expands touched groups; undo restores membership, and undoing ungroup restores positions after free drift | tests/map-groups.test.mjs:38 |
| JS | grouping frees occupied grid seats and grouping undo atomically restores their current grid positions | tests/map-groups.test.mjs:54 |
| JS | grid assignment from the sidebar after grouping releases and restores the seat in the same drag action | tests/map-groups.test.mjs:74 |
| JS | missing members, invalid moves and concurrent relocations cannot partially change a collection | tests/map-groups.test.mjs:85 |
| JS | undoing a whole import layout restores exact coordinates with physics ${physics ? 'on' : 'off'} | tests/map-history.test.mjs:20 |
| JS | rearrangement undo leaves a conflicting peer move or membership change intact for the whole selection | tests/map-history.test.mjs:41 |
| JS | a stale or empty import layout changes no coordinates and adds no history | tests/map-history.test.mjs:61 |
| JS | a later manual drag and a second arrangement can be undone in sequence | tests/map-history.test.mjs:71 |
| JS | a note restored by a peer does not block undoing an earlier deletion | tests/map-history.test.mjs:86 |
| JS | undo after synchronization preserves a newer ${kind} change and still allows the preceding action | tests/map-history.test.mjs:101 |
| JS | a manual move remains undoable after another computer edits the same note text | tests/map-history.test.mjs:130 |
| JS | undo a track deletion after promotion into a partly full grid and a freeform ancestor | tests/map-history.test.mjs:140 |
| JS | undo nested deletions and restore a previously deleted note to its original stage and row | tests/map-history.test.mjs:177 |
| JS | undoing deletion of a freeform folder restores a promoted note’s coordinates and optional slot | tests/map-history.test.mjs:195 |
| JS | deleting empty and occupied grids can be undone with an empty or full parent grid | tests/map-history.test.mjs:205 |
| JS | a missing area creates no history and stale promoted placements or children prevent a partial restore | tests/map-history.test.mjs:226 |
| JS | undo restores appearance-only changes to a plain grid | tests/map-history.test.mjs:243 |
| JS | undo a deletion then a group drop, restoring mixed folders and preserving edits and links | tests/map-history.test.mjs:253 |
| JS | an occupied former seat prevents partial group undo | tests/map-history.test.mjs:271 |
| JS | releasing a mixed selection from nested grids moves free companions and can undo all placements together | tests/map-history.test.mjs:282 |
| JS | a stale release or an occupied former seat cannot apply only part of the move | tests/map-history.test.mjs:310 |
| JS | undoing spacing on a legacy grid preserves edits and uses its current origin | tests/map-history.test.mjs:325 |
| JS | undo restores clipped addresses after a combined shape and spacing change, preserving a later note | tests/map-history.test.mjs:341 |
| JS | undoing an enlargement cannot discard members added after the resize | tests/map-history.test.mjs:352 |
| JS | changing only row spacing preserves column centres, stage membership and the old grid representation on undo | tests/map-history.test.mjs:362 |
| JS | map drawing undo restores paint order and preserves concurrent strokes | tests/map-history.test.mjs:375 |
| JS | bulk drawing deletion has one undo and restores separate layers around surviving neighbours | tests/map-history.test.mjs:387 |
| JS | hover and drag update the drawing without persisting intermediate colors | tests/map-ink-color.test.mjs:29 |
| JS | cancel, exact hex entry and a concurrent change respect the selected record | tests/map-ink-color.test.mjs:44 |
| JS | choosing a hue leaves the shade field open for another deliberate edit | tests/map-ink-color.test.mjs:62 |
| JS | a map marquee can select a label inside a frame separately, or both from outside | tests/map-ink-resize.test.mjs:8 |
| JS | ink handle hit areas use screen pixels and give the closest handle priority | tests/map-ink-resize.test.mjs:18 |
| JS | ink edge and corner resizing preserves the opposite edge, style and original path samples | tests/map-ink-resize.test.mjs:30 |
| JS | proportional sizing anchors the opposite corner or the middle of the opposite side | tests/map-ink-resize.test.mjs:41 |
| JS | text handles scale the font and its actual bounds together through both font limits | tests/map-ink-resize.test.mjs:48 |
| JS | map labels keep explicit blank lines and measure the widest line at the stored font size | tests/map-ink-text.test.mjs:6 |
| JS | text painting preserves literal content and spacing when the canvas has no font ascent metrics | tests/map-ink-text.test.mjs:19 |
| JS | an area reads results of formulas across inline blocks, survives renames of notes and moving a block, and reflects edits | tests/map-metrics.test.mjs:10 |
| JS | note trends use a linear range, preserve blanks, zeroes and formula errors and never serialize computed data | tests/map-metrics.test.mjs:26 |
| JS | identical imported table IDs are scoped to the source block and cannot retarget after it is removed | tests/map-metrics.test.mjs:38 |
| JS | locking a source or a destination clears its result even if stale plaintext is passed | tests/map-metrics.test.mjs:46 |
| JS | addresses must be inside the table and only a series may include multiple cells | tests/map-metrics.test.mjs:59 |
| JS | a deformed area and a slot grid display the measured portion of their real perimeter | tests/map-metrics.test.mjs:67 |
| JS | a progress arc stays on the displayed folder outline while a note is dragged outside | tests/map-metrics.test.mjs:79 |
| JS | a map task ring follows access to its parent, including placement-only updates | tests/map-note-paint.test.mjs:18 |
| JS | overview keeps heat in small shapes and gradually reveals their reusable halo | tests/map-note-paint.test.mjs:35 |
| JS | cached nodes retain their custom colour and a visible outline when themes change | tests/map-note-paint.test.mjs:54 |
| JS | diagonal link culling keeps a crossing even when both endpoint notes are off screen | tests/map-note-paint.test.mjs:66 |
| JS | wide group drag keeps the grabbed caption and restores all selected captions on release | tests/map-note-paint.test.mjs:81 |
| JS | search rings follow the visible shape and stay legible at grid overview zoom in both themes | tests/map-note-paint.test.mjs:104 |
| JS | showing search matches adds an outline while preserving selection, camera, links and note colours | tests/map-note-paint.test.mjs:122 |
| JS | free layout suppresses both manual and shared-tag lines while preserving the route overlay | tests/map-note-paint.test.mjs:144 |
| JS | manual linking previews only a new link between the chosen source and hovered note | tests/map-note-paint.test.mjs:161 |
| JS | returning from the sidebar restores the displayed map even when a linked note is off screen | tests/map-note-return.test.mjs:7 |
| JS | returning uses the displayed camera and the current canvas layout | tests/map-note-return.test.mjs:23 |
| JS | the cue follows one note, expires, and schedules no map paints | tests/map-note-return.test.mjs:51 |
| JS | a checkbox changes its reading marker without moving the anchored text | tests/map-reading.test.mjs:7 |
| JS | the automatic excerpt skips a heading and a tag-only line, and old text-only notes work | tests/map-reading.test.mjs:22 |
| JS | a pinned paragraph follows inserted blocks and text edits, and a route may show another passage | tests/map-reading.test.mjs:28 |
| JS | a sealed placeholder cannot expose a previous excerpt, and external images are skipped | tests/map-reading.test.mjs:42 |
| JS | table excerpts calculate references across blocks even with reused element IDs | tests/map-reading.test.mjs:54 |
| JS | reading activates when zooming toward a note, respects hysteresis, and handles route overrides | tests/map-reading.test.mjs:61 |
| JS | quick-note excerpts require the pointer over the note and enough zoom | tests/map-reading.test.mjs:77 |
| JS | a restored or switched map waits for a new reading gesture | tests/map-reading.test.mjs:95 |
| JS | saved routes belong to a workspace and reference content without storing previews | tests/map-routes.test.mjs:9 |
| JS | deleted and protected stops drop out of playback, restoring a note restores its original stop | tests/map-routes.test.mjs:21 |
| JS | editing replaces a route in place, retaining other routes and rejecting an empty replacement | tests/map-routes.test.mjs:34 |
| JS | a selection box meets the visible bubble, in either drag direction | tests/map-selection.test.mjs:7 |
| JS | each nested map ring encloses its child even when all notes are in one leaf | tests/map-selection.test.mjs:19 |
| JS | dragging a group onto the sidebar keeps the pre-drag layout, including neighbours and pinned notes | tests/map-selection.test.mjs:63 |
| JS | returning from a folder to the map commits only the final map displacement | tests/map-selection.test.mjs:81 |
| JS | a pinned source can transfer the selection and cancellation clears the gesture and capture | tests/map-selection.test.mjs:93 |
| JS | a burst of drag samples uses the latest point per paint and the actual release position | tests/map-selection.test.mjs:109 |
| JS | a grab interrupts camera flight and keeps its material point under the cursor through zoom and pan | tests/map-selection.test.mjs:127 |
| JS | a moving note stays caught at the same point before the drag threshold | tests/map-selection.test.mjs:156 |
| JS | cancelling a burst or switching to pinch cannot replay an old drag sample | tests/map-selection.test.mjs:168 |
| JS | previewing a grid over a loose note and cancelling leaves the loose note in place | tests/map-selection.test.mjs:185 |
| JS | hiding the map pauses queued frames and resumes ongoing work without a catch-up burst | tests/map-selection.test.mjs:202 |
| JS | an expensive physics step yields to painting while a fast map catches up | tests/map-selection.test.mjs:230 |
| JS | a group moves as a unit while aiming and releases the simulation on drop | tests/map-selection.test.mjs:248 |
| JS | continuous wheel zoom paints the camera first, then resumes a moving map | tests/map-selection.test.mjs:264 |
| JS | seat centres round trip to their cell; adjacent seat ranges share precisely one edge | tests/map-slots.test.mjs:6 |
| JS | grid creation honours its origin and finds space around earlier grids and nearby free notes | tests/map-slots.test.mjs:19 |
| JS | new grids leave room for the map drop targets of empty nested and top-level folders | tests/map-slots.test.mjs:30 |
| JS | opening a large grid shows a legible first page; a named cell can always be centred | tests/map-slots.test.mjs:42 |
| JS | a 10,000-seat grid paints only visible marks and reports the actual first free seat | tests/map-slots.test.mjs:52 |
| JS | each grid uses its own spacing for the last drawn seat, drop geometry and camera | tests/map-slots.test.mjs:67 |
| JS | overview zoom only removes seats from the previous level of detail | tests/map-slots.test.mjs:88 |
| JS | dragging the outer corner works across one cell, one row or one column, at both limits | tests/map-slots.test.mjs:102 |
| JS | rectangular tracks draw the seats and stage headings at the same coordinates used for drops and camera | tests/map-slots.test.mjs:112 |
| JS | stage captions follow pans and edits while avoiding repeated or offscreen text measurement | tests/map-slots.test.mjs:127 |
| JS | overview projection uses the exact source bounds and coalesces the final repaint | tests/map-zoom-preview.test.mjs:6 |
| JS | hover, selection, dynamic overlays and the label threshold always render a fresh map | tests/map-zoom-preview.test.mjs:38 |
| JS | only the attachment basename enters search, AI, conflict and map previews | tests/note-attachment.test.mjs:8 |
| JS | restoring a note follows a surviving ancestor and drops links removed on a peer | tests/note-deletion.test.mjs:7 |
| JS | bulk undo clamps old positions and keeps links that were re-added or reordered | tests/note-deletion.test.mjs:21 |
| JS | a large selection is one undo, preserves link order and returns each note to its seat | tests/note-deletion.test.mjs:36 |
| JS | restore the original note and its links without reverting later edits to neighbors | tests/note-deletion.test.mjs:63 |
| JS | undo consecutive deletions of linked notes in reverse order, scoped to their space | tests/note-deletion.test.mjs:82 |
| JS | arbitrary file blocks export as linked binary assets, including empty files | tests/note-export-markdown.test.mjs:12 |
| JS | export round-trips nested notes, relative cross-links, Unicode and shared raster attachments | tests/note-export-markdown.test.mjs:21 |
| JS | export allocates portable and independent paths for folders and conflicting note titles | tests/note-export-markdown.test.mjs:52 |
| JS | Markdown round-trip keeps literal punctuation and brackets in link labels and image captions | tests/note-export-markdown.test.mjs:68 |
| JS | individually sealed records and credential secrets stay out of the manifest | tests/note-export-markdown.test.mjs:80 |
| JS | export retains ordinary formatting, code fences, canvas images, and spreadsheet values | tests/note-export-markdown.test.mjs:101 |
| JS | note find exposes editable text in display order without reading credential or attachment values | tests/note-find-text.test.mjs:6 |
| JS | ordered replacements preserve original styles, including unchanged matches and a zero-width insertion | tests/note-find-text.test.mjs:18 |
| JS | inline drawings and tables with duplicate object IDs keep independent cells, geometry and formulas | tests/note-find-text.test.mjs:27 |
| JS | a saved search selection follows the edited position even among identical words | tests/note-find.test.mjs:6 |
| JS | literal, case and Unicode whole-word matching keep native editor offsets | tests/note-find.test.mjs:18 |
| JS | regex matches expose numbered and named groups, empty matches advance across Unicode | tests/note-find.test.mjs:26 |
| JS | scoped search includes only entire matches and flags locked records | tests/note-find.test.mjs:37 |
| JS | preserving case follows the matched text, literal replacements keep capture syntax verbatim | tests/note-find.test.mjs:42 |
| JS | plain note histories remain separate across projects and revoked handles cannot restore them | tests/note-history-sessions.test.mjs:21 |
| JS | a full lock can interrupt opening a note; both ordinary and sealed checkpoints survive the WebView reload | tests/note-history-sessions.test.mjs:36 |
| JS | protecting a folder parks only its stacks and retires stale plaintext handles | tests/note-history-sessions.test.mjs:57 |
| JS | edits following a failed close stay in the same undo session, even after an empty checkpoint | tests/note-history-sessions.test.mjs:78 |
| JS | opens standalone and compressed Obsidian drawings as editable drawing blocks | tests/note-import-markdown.test.mjs:13 |
| JS | resolves bundled drawing images and retains the original when an object is unavailable | tests/note-import-markdown.test.mjs:30 |
| JS | recognizes the source already saved by older Markdown imports without changing other blocks | tests/note-import-markdown.test.mjs:43 |
| JS | converts basic Markdown and keeps front matter tags in the editable note | tests/note-import-markdown.test.mjs:57 |
| JS | matches explicit paths and unique names, leaving ambiguous and missing links readable | tests/note-import-markdown.test.mjs:87 |
| JS | embeds only bundled raster attachments and retains unsupported references and HTML as text | tests/note-import-markdown.test.mjs:115 |
| JS | repeated embedded photos share an import budget and overflow remains readable | tests/note-import-markdown.test.mjs:143 |
| JS | import plans an independent, nested batch to the right of existing notes | tests/note-import.test.mjs:29 |
| JS | large nested imports pack the real sibling contours and focus at a readable zoom | tests/note-import.test.mjs:45 |
| JS | an existing legacy import uses the fresh nested layout around its current centre | tests/note-import.test.mjs:73 |
| JS | rearranging an import leaves grid seats, pins, drawing groups and outside notes in place | tests/note-import.test.mjs:106 |
| JS | opening a widely spread existing import lands on a real note inside its busiest branch | tests/note-import.test.mjs:138 |
| JS | a legacy import hides its wrapper and a reparented import adds no contour padding | tests/note-import.test.mjs:147 |
| JS | map undo removes the import batch after layout settles and keeps other work | tests/note-import.test.mjs:169 |
| JS | import undo preserves notes changed after import or cited by other notes | tests/note-import.test.mjs:183 |
| JS | import undo keeps an in-place edit to an imported block | tests/note-import.test.mjs:204 |
| JS | import undo keeps notes used by a saved route or a map metric | tests/note-import.test.mjs:215 |
| JS | list markers restart at style and paragraph boundaries and preserve each parent count | tests/note-lists.test.mjs:10 |
| JS | outdenting a child adopts its parent marker and preserves rich text | tests/note-lists.test.mjs:19 |
| JS | only complete leading prefixes start lists | tests/note-lists.test.mjs:31 |
| JS | task shortcuts recognize complete checkbox markers in text or an existing bullet | tests/note-lists.test.mjs:38 |
| JS | task outcomes are exclusive, reversible and leave rich content untouched | tests/note-lists.test.mjs:56 |
| JS | changing the list style retains only outcomes supported by the destination | tests/note-lists.test.mjs:71 |
| JS | a continued task starts open at the same depth and outdent adopts only the parent style | tests/note-lists.test.mjs:84 |
| JS | task counts and preview markers respect mixed lists, nested tasks and malformed legacy fields | tests/note-lists.test.mjs:95 |
| JS | manual size drives collisions, fits a compact seat, and returns to the content size on reset | tests/note-physics.test.mjs:21 |
| JS | custom side stickers survive beside the lock and pin, clear separately, and fit each polygon | tests/note-physics.test.mjs:42 |
| JS | edge markers scale with the node and preference and disappear at overview scale | tests/note-physics.test.mjs:71 |
| JS | an area gently gathers even unlinked notes, leaving room between them | tests/note-physics.test.mjs:85 |
| JS | a dense cluster of linked and tagged bubbles keeps a visible space around every note | tests/note-physics.test.mjs:93 |
| JS | links preserve a gap from the visible outline of a pinned polygon | tests/note-physics.test.mjs:105 |
| JS | compact and sparse contact grids preserve the same ordering for mixed-size circles and polygons | tests/note-physics.test.mjs:115 |
| JS | cached primitive axes scale independently to both radii and preserve corner clearance | tests/note-physics.test.mjs:129 |
| JS | adding multiple links across an area boundary does not multiply the pull on one note | tests/note-physics.test.mjs:150 |
| JS | a crowded layout saved by 0.21 settles with clearance between both bubbles and neighboring outlines | tests/note-physics.test.mjs:159 |
| JS | previews never inspect a sealed payload or expose credential blocks and their text mirrors | tests/note-preview.test.mjs:8 |
| JS | board previews only load embedded raster images, including in rich text frames | tests/note-preview.test.mjs:23 |
| JS | a malformed record yields a disposable placeholder without leaking error text | tests/note-preview.test.mjs:33 |
| JS | the first quick entry is a thumbnail, while Quick Look retains the note order | tests/note-preview.test.mjs:48 |
| JS | Excalidraw thumbnails and Quick Look show the scene before metadata without editing a legacy note | tests/note-preview.test.mjs:57 |
| JS | text previews keep task status, safe images, headings, and the original board composition | tests/note-preview.test.mjs:84 |
| JS | CSV previews decode quoted records and escaped quotes even at a partially read tail | tests/note-preview.test.mjs:103 |
| JS | previews of large tables, code and paragraphs are bounded | tests/note-preview.test.mjs:119 |
| JS | tags retain the original UTF-16 offsets and match case-insensitively across note fields | tests/note-tags.test.mjs:6 |
| JS | URL fragments and paths are excluded from graph tags and inline navigation | tests/note-tags.test.mjs:13 |
| JS | matches only other unsealed notes in the supplied space | tests/note-tags.test.mjs:18 |
| JS | canvas rich blocks preserve searchable code and link text while indexing prose tags | tests/note-tags.test.mjs:24 |
| JS | protected notes require a vault-aware reader until the last one is removed | tests/note-vault.test.mjs:8 |
| JS | remembered access reopens the current envelope without another prompt or plaintext workspace writes | tests/note-vault.test.mjs:55 |
| JS | an expired grant requests the password again and cancellation revokes an in-flight unlock | tests/note-vault.test.mjs:106 |
| JS | data note language and full document stay inside the envelope across edits | tests/note-vault.test.mjs:127 |
| JS | credential entries can only be edited and reopened inside a sealed note | tests/note-vault.test.mjs:141 |
| JS | sealing an open task keeps progress reported since the editor opened | tests/note-vault.test.mjs:165 |
| JS | restyling a closed encrypted note updates only map fields and survives resealing | tests/note-vault.test.mjs:180 |
| JS | legacy public labels stay hidden and preserve the original title and custom fields | tests/note-vault.test.mjs:205 |
| JS | group membership survives protection and ungrouping a locked note overrides its older encrypted metadata | tests/note-vault.test.mjs:246 |
| JS | failed removal of protection leaves the legacy label sealed | tests/note-vault.test.mjs:262 |
| JS | saving a legacy protected note moves its public alias inside the envelope | tests/note-vault.test.mjs:281 |
| JS | stored map labels are single-line Unicode strings of up to 120 code points | tests/note-vault.test.mjs:299 |
| JS | previously private legacy appearance stays private across edits and failed protection removal | tests/note-vault.test.mjs:314 |
| JS | a task state edit survives local saves, workspace deltas and a note lock | tests/note-vault.test.mjs:333 |
| JS | sealing an edit marks the new envelope even after the map record was acknowledged | tests/note-vault.test.mjs:358 |
| JS | only the detached note contains private data across open, edits, map moves and relock | tests/note-vault.test.mjs:375 |
| JS | a slow seal catches up with subsequent edits before it releases the key | tests/note-vault.test.mjs:406 |
| JS | submitting protection keeps an unsaved draft out of queued workspace saves | tests/note-vault.test.mjs:425 |
| JS | after a write failure, retries save the envelope and keep the last changes | tests/note-vault.test.mjs:446 |
| JS | a failed history transition during password removal cannot publish plaintext via autosave | tests/note-vault.test.mjs:468 |
| JS | password removal requires verification and revokes both device keys only on success | tests/note-vault.test.mjs:497 |
| JS | failed plaintext write keeps protection and retries closing with the last edits | tests/note-vault.test.mjs:519 |
| JS | quick editor undo keeps a later map capture and follows the edited entry | tests/quick-note-editor-history.test.mjs:9 |
| JS | quick editor undo declines an overlapping update on another client | tests/quick-note-editor-history.test.mjs:22 |
| JS | older clients can leave quick note paragraphs without unique IDs and dates | tests/quick-note-editor-history.test.mjs:30 |
| JS | new quick entries preserve multiline text, identity, order and search locations across saves | tests/quick-note.test.mjs:7 |
| JS | literal title relevance precedes recency; snippets stay on the matching line | tests/search-location.test.mjs:6 |
| JS | cell matches resolve to table addresses in summary order on canvases and in note blocks | tests/search-location.test.mjs:25 |
| JS | canvas search locates a caption or plain label after other board content | tests/search-location.test.mjs:46 |
| JS | canvas search maps a match in formatted text and code to the right text area | tests/search-location.test.mjs:57 |
| JS | an excerpt near the bottom of a code block maps to the original offsets after rich text and nested tables | tests/search-location.test.mjs:70 |
| JS | global regex positions map across formatting runs and block separators | tests/search-location.test.mjs:86 |
| JS | opening a global result in CRLF code lands on the textarea characters | tests/search-location.test.mjs:95 |
| JS | a visual divider preserves search offsets in ordinary notes and canvas text | tests/search-location.test.mjs:104 |
| JS | plain legacy notes open at the right paragraph and metadata-only results have no body target | tests/search-location.test.mjs:114 |
| JS | literal case folding keeps original UTF-16 offsets before and inside an expanded character | tests/search-location.test.mjs:125 |
| JS | the standalone desktop worker sends the same range as the module worker | tests/search-location.test.mjs:134 |
| JS | a deferred regex compilation error keeps the worker and its corpus usable | tests/search-location.test.mjs:144 |
| JS | literal typing matches punctuation and preserves lowercase semantics in mixed Unicode text | tests/search-location.test.mjs:156 |
| JS | compact results materialize only the requested preview, preserving offsets and privacy | tests/search-location.test.mjs:168 |
| JS | occurrence navigation bounds each worker response and continues at the next original offset | tests/search-location.test.mjs:183 |
| JS | later hits use the same Unicode boundaries and field scope as the search result | tests/search-location.test.mjs:201 |
| JS | a new session prefills the last confirmed HTTPS endpoint and keeps its port | tests/server-address.test.mjs:13 |
| JS | reopening the dialog remembers an address for the session if storage is unavailable | tests/server-address.test.mjs:37 |
| JS | hints, assistive technology and shortcut dispatch agree on the platform modifier | tests/shortcuts.test.mjs:5 |
| JS | linked hover stops at the closest displayed parent and tolerates malformed paths | tests/sidebar-tree.test.mjs:6 |
| JS | sidebar places each note inside its folder and keeps unassigned and orphan notes at root | tests/sidebar-tree.test.mjs:18 |
| JS | folding a large branch skips its descendants, reopening shows their current membership | tests/sidebar-tree.test.mjs:34 |
| JS | confirmation and success distinguish managed server backups from external copies | tests/space-protection.test.mjs:6 |
| JS | the edit button fits beside a track name and above its stage headings | tests/stage-controls.test.mjs:5 |
| JS | a track filling the width can place settings above its stages with note labels hidden | tests/stage-controls.test.mjs:16 |
| JS | a three-stage track can insert at either end or either internal boundary | tests/stage-insert-controls.test.mjs:9 |
| JS | wide tracks expose only in-view insert targets, and full tracks expose none | tests/stage-insert-controls.test.mjs:17 |
| JS | only the pointed title reveals its grip and keeps it active on the way from the text | tests/stage-reorder-gesture.test.mjs:34 |
| JS | dragging a handle previews one insertion and commits only the final slot on release | tests/stage-reorder-gesture.test.mjs:49 |
| JS | click, releasing over the source, dropping outside and cancelled touch do not reorder | tests/stage-reorder-gesture.test.mjs:66 |
| JS | the stage heading still moves or renames the track, and modifiers retain their gestures | tests/stage-reorder-gesture.test.mjs:81 |
| JS | holding a dragged stage at the viewport edge reveals and reaches the last of 100 stages | tests/stage-reorder-gesture.test.mjs:94 |
| JS | only the revealed or dragged stage paints dots; hovering never moves its text | tests/stage-reorder-render.test.mjs:20 |
| JS | a caption and its grip have distinct click targets even in the smallest visible column | tests/stage-reorder-render.test.mjs:43 |
| JS | a one-stage track and the overview zoom have no reorder handles | tests/stage-reorder-render.test.mjs:60 |
| JS | a 24-unit stage keeps both the name and reorder target accessible at reading zoom | tests/stage-reorder-render.test.mjs:67 |
| JS | a rightward drop marks the trailing edge and a leftward drop marks the leading edge | tests/stage-reorder-render.test.mjs:80 |
| JS | reordering a full track moves complete columns between duplicate labels, preserving rows through reload | tests/stage-reorder.test.mjs:20 |
| JS | consecutive stage moves undo in order using current contents and map origin | tests/stage-reorder.test.mjs:41 |
| JS | invalid moves and a drop in place leave the workspace and undo queue intact | tests/stage-reorder.test.mjs:61 |
| JS | insert places an empty intermediate stage among repeated names and preserves every row through reload and undo | tests/stage-structure.test.mjs:31 |
| JS | delete reserves matching free rows first and leaves the destination and unrelated stages in place | tests/stage-structure.test.mjs:44 |
| JS | undoing insertion releases new notes onto the map while restoring the other columns | tests/stage-structure.test.mjs:59 |
| JS | undo uses the current grid origin, retains later note edits and keeps extra rows required by newly created notes | tests/stage-structure.test.mjs:80 |
| JS | release onto map avoids another track, retains rows in order and restores moved notes after physics moves them | tests/stage-structure.test.mjs:93 |
| JS | invalid targets, capacity limits, max columns and the final remaining stage are atomic | tests/stage-structure.test.mjs:110 |
| JS | unnamed grids and tracks keep a draggable handle without painting a title | tests/stage-track-drag.test.mjs:34 |
| JS | clicking a grid title or vacant cell selects the entire grid, while notes and background take their own selection | tests/stage-track-drag.test.mjs:50 |
| JS | the whole grid context targets the clicked title or vacant seat and survives touch release | tests/stage-track-drag.test.mjs:77 |
| JS | a marquee around a grid or stage track selects the whole object for reversible deletion | tests/stage-track-drag.test.mjs:95 |
| JS | full enclosure takes precedence over intersecting notes, while partial and additive marquees pick notes | tests/stage-track-drag.test.mjs:128 |
| JS | a one-seat grid can be selected separately from its only note | tests/stage-track-drag.test.mjs:155 |
| JS | Control and Command toggle individual notes including in the margin of an occupied seat | tests/stage-track-drag.test.mjs:167 |
| JS | dragging from an occupied seat margin moves the note without moving its grid or track | tests/stage-track-drag.test.mjs:183 |
| JS | dragging a stage heading or empty seat moves the whole track, preserving the occupied seats | tests/stage-track-drag.test.mjs:199 |
| JS | track gestures respect Shift selection, note drag, pan, corner resize and cancellation | tests/stage-track-drag.test.mjs:218 |
| JS | double click renames the pointed stage, creates in an empty seat, and opens occupied notes | tests/stage-track-drag.test.mjs:240 |
| JS | ordinary grid interiors still select by rectangle; hidden stage headings have no hit zone | tests/stage-track-drag.test.mjs:255 |
| JS | double click creates directly in an ordinary grid cell at the current zoom | tests/stage-track-drag.test.mjs:262 |
| JS | the stage context menu targets the named column and releases a pending touch gesture | tests/stage-track-drag.test.mjs:275 |
| JS | a group stays in the chosen stage, wraps up the column and undoes in one step | tests/stage-track.test.mjs:15 |
| JS | sidebar entry starts new notes in the first stage and keeps existing stages | tests/stage-track.test.mjs:29 |
| JS | two positions in a stage can swap, while dropping across stages leaves existing work in its stage | tests/stage-track.test.mjs:41 |
| JS | editing a track preserves stages, compacts within a column and restores labels on undo | tests/stage-track.test.mjs:52 |
| JS | navigation skips deleted pages and branches only after a successful visit | tests/tab-memory.test.mjs:5 |
| JS | each visit has its own location until the revision changes or the note locks | tests/tab-memory.test.mjs:21 |
| JS | closed stack is bounded, de-duplicates and skips missing or already open tabs | tests/tab-memory.test.mjs:37 |
| JS | duplicate labels use minimal folder paths and stable numbers for siblings only | tests/tab-memory.test.mjs:47 |
| JS | numeric series use exact signed decimal steps, with one template copied literally | tests/table-autofill.test.mjs:16 |
| JS | geometric progression requires at least three consistent nonzero terms | tests/table-autofill.test.mjs:31 |
| JS | long geometric series preserve their actual magnitude beyond the floating-point range | tests/table-autofill.test.mjs:41 |
| JS | localized dates preserve layout, leap days, elapsed-day and calendar-month steps | tests/table-autofill.test.mjs:52 |
| JS | local calendar labels, numbered text and unmatched cycles | tests/table-autofill.test.mjs:67 |
| JS | upward fill uses independent numeric/date/formula lanes, honors absolute refs and preserves sources | tests/table-autofill.test.mjs:78 |
| JS | reverse fill aligns mixed cyclic templates, blanks clear destination and formulas recalculate | tests/table-autofill.test.mjs:87 |
| JS | locked tables, unchanged fills, and invalid destinations preserve the original sparse map | tests/table-autofill.test.mjs:96 |
| JS | copy repeats original values, blanks and frozen formula results in either direction | tests/table-autofill.test.mjs:106 |
| JS | cursor preview evaluates pending ranges, newly added cells and back-references from another block | tests/table-autofill.test.mjs:130 |
| JS | numeric data marked as row and column headers becomes chart labels | tests/table-charts.test.mjs:11 |
| JS | category labels and series come from headers; zeros, errors, empty rows and trailing space stay distinct | tests/table-charts.test.mjs:22 |
| JS | two-row and one-row selections make a single horizontal series | tests/table-charts.test.mjs:51 |
| JS | a numeric-only selection preserves every column and takes its category numbers from real rows | tests/table-charts.test.mjs:64 |
| JS | categories with numeric years and a textual header stay labels; blanks and missing source are supported | tests/table-charts.test.mjs:76 |
| JS | find in selected table cells respects disjoint headers, sparse cells and empty ranges | tests/table-editing.test.mjs:9 |
| JS | canvas formula bar stays clear of the selected cell and the docks at the screen edges | tests/table-editing.test.mjs:22 |
| JS | Tab follows the reading order and releases focus at both ends | tests/table-editing.test.mjs:35 |
| JS | modified arrow keys navigate across filled runs and gaps within the table | tests/table-editing.test.mjs:43 |
| JS | pasting one value fills the selected rectangle and shifts each copied formula from its original cell | tests/table-editing.test.mjs:56 |
| JS | cut moves once and a multi-cell paste preserves its shape and expands the table | tests/table-editing.test.mjs:66 |
| JS | bounded sparse tables and case-insensitive, quoted table names | tests/table-engine.test.mjs:19 |
| JS | operators, functions, editable raw text, English and Russian number entry | tests/table-engine.test.mjs:52 |
| JS | references cross tables in either direction; ranges skip blanks and text and preserve zero | tests/table-engine.test.mjs:100 |
| JS | formula updates, circular errors across tables, dependencies and unrelated cells | tests/table-engine.test.mjs:144 |
| JS | rename, duplicate, shift and delete references without altering quoted text or raw entries | tests/table-engine.test.mjs:169 |
| JS | long dependency chains and reverse-ordered references evaluate without overflowing the call stack | tests/table-engine.test.mjs:188 |
| JS | successive clicks add arguments and separate a following argument at the caret | tests/table-reference-pick.test.mjs:20 |
| JS | dragging updates one argument and subsequent clicks accept local and qualified references | tests/table-reference-pick.test.mjs:28 |
| JS | respects selections, explicit operators, and decimal-comma formulas | tests/table-reference-pick.test.mjs:40 |
| JS | a single operand and functions with fixed arity replace an occupied slot | tests/table-reference-pick.test.mjs:49 |
| JS | color spans preserve source text, scoped names, reversed ranges and repeated references | tests/table-references.test.mjs:10 |
| JS | system colours update the open document without replacing the saved mode or overriding a fixed palette | tests/theme.test.mjs:5 |
| JS | mixed and overlapping sidebar rows remove only explicitly selected records, in one undo step | tests/tree-deletion.test.mjs:18 |
| JS | undo merges current note and folder metadata and keeps newly added notes and links | tests/tree-deletion.test.mjs:30 |
| JS | a stale selection cannot remove part of a batch and a blank selection does nothing | tests/tree-deletion.test.mjs:41 |
| JS | after a peer conflict undo consumes only that batch and preserves the older deletion | tests/tree-deletion.test.mjs:49 |
| JS | a deleted grid and a parent can be selected together, seats and encrypted records survive undo | tests/tree-deletion.test.mjs:67 |
| JS | deleting only folders also restores the locations of notes deleted in a previous action | tests/tree-deletion.test.mjs:82 |
| JS | a freed grid member subsequently moved on a peer keeps its new coordinates | tests/tree-deletion.test.mjs:91 |
| JS | new dictation follows the built-in interface language and preserves an explicit choice | tests/voice-capture.test.mjs:10 |
| JS | model downloads and readiness checks select the same backend as dictation | tests/voice-capture.test.mjs:35 |
| JS | microphone audio becomes a canonical little-endian 16 kHz mono WAV | tests/voice-capture.test.mjs:49 |
| JS | an unplugged preferred microphone falls back to default without retrying rejected permission | tests/voice-capture.test.mjs:65 |
| JS | the transcript replaces the selection, fitting the surrounding typed draft | tests/voice-capture.test.mjs:83 |
| JS | dictation ignores quiet intervals, previews continuous speech and commits the phrase on a pause | tests/voice-capture.test.mjs:98 |
| JS | a stale live preview cannot overwrite completed text or arrive after cancellation | tests/voice-capture.test.mjs:113 |
| JS | incremental PCM produces gapless, reusable 16 kHz excerpts at different microphone rates | tests/voice-capture.test.mjs:147 |
| JS | quiet speech survives the room gate and a long utterance breaks at a breath before the hard limit | tests/voice-capture.test.mjs:171 |
| JS | final decoding waits for a scoped preview cancellation and never drops the next phrase | tests/voice-capture.test.mjs:181 |
| JS | slow decoding skips queued prefixes with too little new speech | tests/voice-capture.test.mjs:199 |
| JS | Auto displays its first pending draft and supplies the source phrase before the final starts | tests/voice-capture.test.mjs:219 |
| JS | a WebView that requires a native-rate context drains the final worklet samples on Stop | tests/voice-capture.test.mjs:236 |
| JS | a short mid-sentence endpoint keeps its following context for Whisper | tests/voice-refinement.test.mjs:5 |
| JS | unused silence at an endpoint supplies the next word with pre-roll | tests/voice-refinement.test.mjs:23 |
| JS | slow live decoding receives every sample once, in order, and drains a short tail on Stop | tests/voice-stream.test.mjs:8 |
| JS | closing a note during a native push or final cannot publish text into the next capture | tests/voice-stream.test.mjs:33 |
| JS | a decoder failure stops consuming new microphone frames and is reported on Stop | tests/voice-stream.test.mjs:51 |
| JS | ordered Whisper corrections keep later live words visible and keep drafts if refinement fails | tests/voice-stream.test.mjs:68 |
| JS | an uninterrupted accurate recording is split into contiguous bounded clips, and silence stays empty | tests/voice-stream.test.mjs:90 |
| JS | locking a workspace while Whisper refines an utterance drops the result and all queued work | tests/voice-stream.test.mjs:105 |
| JS | the first transcript replaces the original selection, subsequent delayed words preserve a newly selected edit | tests/voice-stream.test.mjs:119 |
| JS | a late native Start is cancelled before a newly opened capture checks its model | tests/voice-stream.test.mjs:186 |
| JS | pressing Stop during cold start releases the mic immediately and decodes the very first sample through the tail | tests/voice-stream.test.mjs:212 |
| JS | a fresh Accurate installation offers the combined size once and opens the mic only after both explicit downloads | tests/voice-stream.test.mjs:241 |
| JS | an installed Accurate model starts offline when no optional preview is installed | tests/voice-stream.test.mjs:267 |
| JS | a delayed workspace operation announces its stage and can be retried after an error | tests/workspace-activity.test.mjs:5 |
| JS | a suggested local copy name is unique even for long, non-ASCII names | tests/workspace-backups.test.mjs:15 |
| JS | maintenance archives have no effect on the rolling count and both sections show the newest first | tests/workspace-backups.test.mjs:28 |
| JS | restored folder reuses native session, writes to the copy and carries no server connection | tests/workspace-backups.test.mjs:42 |
| JS | a restore interrupted by locking or by a project switch closes only the new session | tests/workspace-backups.test.mjs:62 |
| JS | existing folders, wrong names, damaged payloads and encryption downgrades never become an active copy | tests/workspace-backups.test.mjs:77 |
| JS | grouping freezes coordinates against free drift and divergent group translations conflict as entire points | tests/workspace-merge.test.mjs:9 |
| JS | independent notes, new notes, deletes and future fields survive without mutating sources | tests/workspace-merge.test.mjs:24 |
| JS | different changes to the same document need a choice and keep its version intact | tests/workspace-merge.test.mjs:36 |
| JS | opaque note payloads conflict, while passive views and drift merge with real edits | tests/workspace-merge.test.mjs:46 |
| JS | renaming or clearing a locked note merges with synced style and ciphertext changes | tests/workspace-merge.test.mjs:57 |
| JS | edited versus deleted shows both versions and restoring also repairs incoming links | tests/workspace-merge.test.mjs:72 |
| JS | area properties, routes, settings and note links merge independently | tests/workspace-merge.test.mjs:82 |
| JS | two peers independently merge parallel insertions in the same order | tests/workspace-merge.test.mjs:98 |
| JS | restoring targets from opposite peers repairs only incoming links the survivor still wanted | tests/workspace-merge.test.mjs:105 |
| JS | an incoming independent edit preserves editor references and typing during the disk write | tests/workspace-reconcile.test.mjs:17 |
| JS | a superseded merge leaves the live workspace and the autosave baseline alone | tests/workspace-reconcile.test.mjs:36 |
| JS | native merge keeps live typing, sends only choices and advances the autosave baseline | tests/workspace-reconcile.test.mjs:45 |
| JS | merging a note keeps the server project title separate from the document | tests/workspace-reconcile.test.mjs:71 |
| JS | committing a route created by another device clears fingerprints of newly sealed notes only | tests/workspace-reconcile.test.mjs:80 |
| JS | a failed catalog edit is not replayed after its note becomes protected | tests/workspace-storage.test.mjs:47 |
| JS | folder autosave retries the identical request before sending edits made since a lost reply | tests/workspace-storage.test.mjs:69 |
| JS | catalog writes only the folder link and supports a library with no open space | tests/workspace-storage.test.mjs:90 |
| JS | temporary fallback saves local edits and restores the chosen folder on restart | tests/workspace-storage.test.mjs:104 |
| JS | save retries retain the last revision and folder payloads never flow into the catalog | tests/workspace-storage.test.mjs:136 |
| JS | a missing or downgraded encrypted folder is not silently reopened | tests/workspace-storage.test.mjs:155 |
| JS | returning to an unlocked folder reads its latest data without asking for a password | tests/workspace-storage.test.mjs:160 |
| JS | a key invalidated after inspection prompts again, while a failed read reports the error | tests/workspace-storage.test.mjs:171 |
| JS | open tasks preserve original block coordinates in notes and nested canvases | tests/workspace-tasks.test.mjs:8 |
| JS | omit private sources, closed links and text that only looks like a checkbox | tests/workspace-tasks.test.mjs:19 |
| JS | Ctrl+Shift+T restores the last closed text tab with the original caret and scroll | tools/ui-check/editor-view-regressions.mjs:80 |
| JS | Ctrl+Shift+T restores the last closed CSV tab in table mode at the selected record | tools/ui-check/editor-view-regressions.mjs:96 |
| JS | ordinary notes restore an inline spreadsheet and its selected cells | tools/ui-check/editor-view-regressions.mjs:116 |
| JS | canvas restores a manually positioned camera and selected object | tools/ui-check/editor-view-regressions.mjs:124 |
| JS | code without edits restores its cursor and scroll without adding undo history | tools/ui-check/editor-view-regressions.mjs:161 |
| JS | direct map links keep the first circle while the tree can find a target beyond the first page | tools/ui-check/folder-regressions.mjs:77 |
| JS | tile ranges follow display order, preserve explicit Ctrl choices and move together | tools/ui-check/folder-regressions.mjs:102 |
| JS | note menus keep their source in tiles, tree and list and keep private content out of link search | tools/ui-check/folder-regressions.mjs:131 |
| JS | tiles keep distant items readable and scroll at every size, with a separate view per folder | tools/ui-check/folder-regressions.mjs:175 |
| JS | one undo restores the old spread, then hand placement survives tile sorting | tools/ui-check/folder-regressions.mjs:234 |
| JS | opening an old folder never silently moves overlapping notes before Arrange and undo | tools/ui-check/folder-regressions.mjs:267 |
| JS | a drawing-only folder opens as a map and stays reachable from explicit tiles | tools/ui-check/folder-regressions.mjs:284 |
| JS | dragging tiles into a child folder updates its count and undo restores the original map positions | tools/ui-check/folder-regressions.mjs:302 |
| JS | new notes in a folder list get individual positions on its map | tools/ui-check/folder-regressions.mjs:323 |
| JS | creating a folder via Move includes the grouped frame and Ctrl+Z restores it | tools/ui-check/folder-regressions.mjs:340 |
| JS | the current destination is disabled and legacy stack repair is undoable | tools/ui-check/folder-regressions.mjs:353 |
| JS | mixed-source selection leaves the existing member in place | tools/ui-check/folder-regressions.mjs:368 |
| JS | a grid seat highlights before a drop from the panel, then accepts it | tools/ui-check/folder-regressions.mjs:377 |
| JS | links hover between the tree, folder and main map without selecting or navigating | tools/ui-check/folder-regressions.mjs:397 |
| JS | thumbnails, keyboard navigation, privacy, editor and return to the same folder | tools/ui-check/quick-look-regressions.mjs:54 |
| JS | drawing folders default to thumbnails and release off-screen boards | tools/ui-check/quick-look-regressions.mjs:96 |
| JS | a short Space on the graph previews, dragging still pans, the list follows its own order | tools/ui-check/quick-look-regressions.mjs:116 |
| JS | marquee, Delete, one Undo, reload restores stroke geometry and layers | tools/ui-check/scenarios.mjs:67 |
| JS | replace in selection stays on the selected occurrence after inserting text before it | tools/ui-check/scenarios.mjs:92 |
| JS | replace in selected table cells respects the selected range and can be undone | tools/ui-check/scenarios.mjs:114 |
| JS | typing a map quick entry keeps the caret when the dictation download offer arrives | tools/ui-check/scenarios.mjs:118 |
| JS | the quick entry checkmark and shortcut finish dictation, wait for the last words and preserve an unsuccessful draft | tools/ui-check/scenarios.mjs:146 |
| JS | quick entry drafts follow their own notes across the map and editors until saved or discarded | tools/ui-check/scenarios.mjs:189 |
| JS | a session lock clears open and parked quick drafts, and a password-protected note never parks a draft | tools/ui-check/scenarios.mjs:269 |
| JS | global search reveals captions and text inside an embedded drawing below the fold | tools/ui-check/scenarios.mjs:319 |
| JS | an incoming peer edit updates an open search without interrupting typing or revealing sealed notes | tools/ui-check/scenarios.mjs:356 |
| JS | a failed save keeps the current CSV cell, table tools and undo usable until retry | tools/ui-check/scenarios.mjs:403 |
| JS | workspace search explains why a space containing only protected notes has no results | tools/ui-check/scenarios.mjs:431 |
| JS | keeps the selected occurrence and scroll position when an unrelated folder changes | tools/ui-check/search-actions-regressions.mjs:76 |
| JS | keeps a removed folder scoped until an explicit switch to the entire workspace | tools/ui-check/search-actions-regressions.mjs:97 |
| JS | resumes only the original scope when the folder returns and drops obsolete match offsets | tools/ui-check/search-actions-regressions.mjs:121 |
| JS | reveals one match in a nested tile view and on both maps without opening its editor | tools/ui-check/search-actions-regressions.mjs:145 |
| JS | offers creation only for ordinary queries, uses the folder filter and preserves the title | tools/ui-check/search-actions-regressions.mjs:179 |
| JS | New note, Ctrl+N, and the type menu use the same open folder | tools/ui-check/search-actions-regressions.mjs:208 |
| JS | creation from an editor respects an explicit top-level destination and keeps the open draft | tools/ui-check/search-actions-regressions.mjs:225 |
| JS | keeps focus and disjoint columns after undoing a cut | tools/ui-check/sheet-edge-regressions.mjs:50 |
| JS | undoes formula reference picks individually without leaving the edit | tools/ui-check/sheet-edge-regressions.mjs:66 |
| JS | can undo a range picked from another table in the middle of a formula | tools/ui-check/sheet-edge-regressions.mjs:95 |
| JS | keeps multiline cells intact on Tab, editing, copy and undo | tools/ui-check/sheet-edge-regressions.mjs:111 |
| JS | dropping a rich selection between letters copies only that span and undoes in the destination | tools/ui-check/tab-transfer-regressions.mjs:134 |
| JS | dragging the image itself copies the original into a split paragraph and undoes as one edit | tools/ui-check/tab-transfer-regressions.mjs:141 |
| JS | passing over a tab briefly never opens it or moves text out of the source | tools/ui-check/tab-transfer-regressions.mjs:151 |
| JS | destination '+kind+' accepts '+(media?'an image':'selected text')+' and undoes the transfer | tools/ui-check/tab-transfer-regressions.mjs:176 |
| JS | follows a task pushed past Show more by an insertion, then advances on completion | tools/ui-check/tasks-return-regressions.mjs:51 |
| JS | keeps focus after undo and skips completed tasks even when a label repeats | tools/ui-check/tasks-return-regressions.mjs:65 |
| JS | closing a background tab with the mouse preserves the editor selection and typing | tools/ui-check/travel-regressions.mjs:64 |
| JS | long duplicates retain a visible identity after a keyboard reorder | tools/ui-check/travel-regressions.mjs:81 |
| JS | returning to a long list keeps the edited note visible after resorting | tools/ui-check/travel-regressions.mjs:106 |
| JS | returning to a deeply nested folder reveals its tree row without taking focus from the list | tools/ui-check/travel-regressions.mjs:121 |
| JS | mouse side buttons traverse a folder, its list and the editor once per click | tools/ui-check/travel-regressions.mjs:149 |
| JS | links, tab switches and Esc participate in the same back and forward history | tools/ui-check/travel-regressions.mjs:173 |
| JS | only duplicate names get a suffix and restoring a tab keeps its position | tools/ui-check/travel-regressions.mjs:193 |
| JS | reopens the last closed tab with the strip hidden and clears stale forward history on a new branch | tools/ui-check/travel-regressions.mjs:217 |
| JS | closed protected titles stay masked and cancelling Back leaves the history cursor intact | tools/ui-check/travel-regressions.mjs:234 |
