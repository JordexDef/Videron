# Граница клиента с Wails

Экспортированные методы *client.App. При переносе восстанавливаем контракт операции. Код UI не должен читать ключи самостоятельно.

| Метод | Определение |
| --- | --- |
| AcceptedPatchRevision | internal/client/library_api.go:86 |
| AgentClientConfig | internal/client/agent_mcp.go:66 |
| AnswerAgentPermission | internal/client/agent_acp.go:36 |
| AuthorizeNativeVoice | internal/client/native_voice.go:9 |
| CancelVoice | internal/client/voice.go:41 |
| CancelVoicePreview | internal/client/voice.go:51 |
| CancelVoiceStream | internal/client/native_stream_voice.go:21 |
| CatalogRevision | internal/client/library_api.go:78 |
| ChangeProjectPassword | internal/client/library_api.go:141 |
| CheckFolderSpace | internal/client/folder_space.go:131 |
| CloseAgentAccess | internal/client/agent_mcp.go:31 |
| CloseAgentRun | internal/client/agent_acp.go:32 |
| CloseFolderSpace | internal/client/folder_space.go:85 |
| CloseNoteEditor | internal/client/note_session.go:58 |
| CommitFolderMerge | internal/client/folder_space.go:149 |
| CommitFolderMergeChoices | internal/client/folder_merge_api.go:22 |
| ConnectSpaceServer | internal/client/folder_server.go:70 |
| ConnectedServerTicket | internal/client/sync_projects.go:79 |
| ConsumeSessionLock | internal/client/app.go:114 |
| CreateFolderSpace | internal/client/folder_space.go:46 |
| CreateServerBackup | internal/client/server_backups.go:20 |
| CreateServerProject | internal/client/sync_projects.go:44 |
| DeleteFolderSpace | internal/client/folder_space.go:91 |
| DeleteServerProject | internal/client/sync_projects.go:67 |
| DiscardSyncServerTicket | internal/client/sync_projects.go:154 |
| DisconnectSpaceServer | internal/client/folder_server.go:107 |
| EnableCloseGuard | internal/client/app.go:167 |
| EnrollSavedUnlock | internal/client/saved_unlock.go:148 |
| EnrollTouchID | internal/client/touch_id.go:253 |
| FinishClose | internal/client/app.go:183 |
| FinishNativeVoice | internal/client/native_voice.go:35 |
| FinishVoiceStream | internal/client/native_stream_voice.go:17 |
| FolderPatchRevision | internal/client/folder_merge_api.go:36 |
| FolderSpaceLineage | internal/client/folder_space.go:116 |
| ForgetAgentClient | internal/client/agent_mcp.go:75 |
| ForgetEditorHistories | internal/client/note_session.go:143 |
| ForgetRememberedNotes | internal/client/note_session.go:70 |
| ForgetSavedUnlock | internal/client/saved_unlock.go:152 |
| ForgetSuspendedFolderKeys | internal/client/folder_space.go:73 |
| ForgetTouchID | internal/client/touch_id.go:257 |
| GetAgentRun | internal/client/agent_acp.go:19 |
| InspectSpaceFolder | internal/client/folder_space.go:19 |
| IsProjectProtected | internal/client/library_api.go:54 |
| JoinSpaceServer | internal/client/folder_server.go:126 |
| ListAgentClients | internal/client/agent_mcp.go:48 |
| ListServerProjects | internal/client/sync_projects.go:24 |
| ListSyncDevices | internal/client/space_protection.go:143 |
| Load | internal/client/library_api.go:48 |
| LockNote | internal/client/note_session.go:64 |
| LockProject | internal/client/library_api.go:108 |
| LockSession | internal/client/library_api.go:116 |
| ManagedServerFolder | internal/client/managed_space.go:15 |
| MatchingServerFolders | internal/client/folder_server.go:144 |
| MoveFolderSpace | internal/client/managed_space.go:35 |
| NativeVoiceDevices | internal/client/native_voice.go:5 |
| NewProtectedFolder | internal/client/space_protection.go:18 |
| OpenAgentAccess | internal/client/agent_mcp.go:5 |
| OpenFolder | internal/client/files.go:37 |
| OpenFolderSpace | internal/client/folder_space.go:28 |
| OpenFolderSpaceWithSavedKey | internal/client/saved_unlock.go:160 |
| OpenFolderSpaceWithTouchID | internal/client/touch_id.go:265 |
| OpenPairedAgentAccess | internal/client/agent_mcp.go:9 |
| PickFolder | internal/client/files.go:33 |
| PollFolderSpace | internal/client/folder_space.go:126 |
| PrepareFolderMerge | internal/client/folder_merge_api.go:11 |
| PrepareVoice | internal/client/voice.go:25 |
| PrepareVoiceStream | internal/client/voice.go:15 |
| PreviewSealedNote | internal/client/note_session.go:34 |
| PreviewVoiceLanguage | internal/client/voice.go:43 |
| ProtectFolderSpace | internal/client/space_protection.go:58 |
| ProtectNote | internal/client/note_session.go:40 |
| ProtectProject | internal/client/library_api.go:135 |
| PushVoiceStream | internal/client/native_stream_voice.go:13 |
| ReadEditorHistory | internal/client/note_session.go:130 |
| ReadNativeVoice | internal/client/native_voice.go:31 |
| ReadNoteImport | internal/client/note_import.go:7 |
| RegisterAgentClient | internal/client/agent_mcp.go:57 |
| RegisterSyncDevice | internal/client/space_protection.go:158 |
| RemoveProjectPassword | internal/client/library_api.go:153 |
| RenameServerProject | internal/client/sync_projects.go:54 |
| ResetAgentConnections | internal/client/agent_mcp.go:35 |
| ResolveAgentCall | internal/client/agent_mcp.go:40 |
| RestoreServerBackup | internal/client/server_backups.go:48 |
| ResumeFolderSpace | internal/client/folder_space.go:37 |
| ResumeNote | internal/client/note_session.go:22 |
| RevokeSyncDevice | internal/client/space_protection.go:169 |
| Save | internal/client/library_api.go:129 |
| SaveCatalogPatch | internal/client/library_api.go:102 |
| SaveDrawing | internal/client/files.go:42 |
| SaveFolderBranch | internal/client/folder_space.go:146 |
| SaveFolderPatch | internal/client/folder_merge_api.go:46 |
| SaveFolderSpace | internal/client/folder_space.go:62 |
| SaveLanguageTemplate | internal/client/files.go:51 |
| SaveNoteAttachment | internal/client/files.go:66 |
| SavedUnlockStatus | internal/client/saved_unlock.go:129 |
| SealNote | internal/client/note_session.go:49 |
| SelectServerProject | internal/client/sync_projects.go:34 |
| ServerBackupPolicy | internal/client/space_protection.go:46 |
| ServerBackups | internal/client/server_backups.go:17 |
| ServerConnection | internal/client/folder_server.go:48 |
| SetServerAutoConnect | internal/client/folder_server.go:56 |
| SetServerBackupLimit | internal/client/server_backups.go:23 |
| SetServerRequirePostQuantum | internal/client/folder_server.go:62 |
| StartAgentRun | internal/client/agent_acp.go:9 |
| StartNativeVoice | internal/client/native_voice.go:23 |
| StartPythonScript | internal/client/python.go:7 |
| StartVoiceStream | internal/client/native_stream_voice.go:5 |
| StopAgentRun | internal/client/agent_acp.go:28 |
| StopNativeVoice | internal/client/native_voice.go:39 |
| StopPythonScript | internal/client/python.go:28 |
| StoreEditorHistory | internal/client/note_session.go:120 |
| SuspendFolderSpace | internal/client/folder_space.go:79 |
| SyncSpaceServer | internal/client/folder_server.go:88 |
| TakeResumeNote | internal/client/library_api.go:123 |
| TouchIDStatus | internal/client/touch_id.go:249 |
| TranscribeVoice | internal/client/voice.go:33 |
| UnlockNote | internal/client/note_session.go:28 |
| UnlockNoteFor | internal/client/note_session.go:16 |
| UnlockNoteForWithSavedKey | internal/client/saved_unlock.go:164 |
| UnlockNoteForWithTouchID | internal/client/touch_id.go:269 |
| UnlockProject | internal/client/library_api.go:60 |
| UnlockProjectWithSavedKey | internal/client/saved_unlock.go:156 |
| UnlockProjectWithTouchID | internal/client/touch_id.go:261 |
| VerifySyncServer | internal/client/sync_projects.go:144 |
| VoiceStatus | internal/client/voice.go:9 |
| VoiceStreamStatus | internal/client/voice.go:11 |
| WaitSpaceServerChange | internal/client/folder_server.go:99 |
| WriteNoteExport | internal/client/note_export.go:16 |
| WritePythonInput | internal/client/python.go:24 |

# Настройки на устройстве

Указатель к обращениям localStorage в интерфейсе. Отдельно проверять резервные пути запуска без Go.

| Операция | Строка |
| --- | --- |
| try {const saved = localStorage.getItem(profileKey); if (Array.from(profile.options).some(o => o.value === saved)) profile.value = saved} catch {} | frontend/agent-panel.js:119 |
| localStorage.setItem(profileKey,profile.value); | frontend/agent-panel.js:146 |
| if(native)await native.Save(json);else localStorage.setItem(storageKey,json); | frontend/app.js:749 |
| library=readLibrary(localStorage.getItem(storageKey)); | frontend/app.js:4276 |
| if(saved!==revision)localStorage.setItem(storageKey,serializeLibrary(catalogWithStartupFolder(library,deferredStartupFolder))); | frontend/app.js:4458 |
| try { value=localStorage.getItem(prefix+space)\|\|'' } catch {} | frontend/conflict-deferral.js:9 |
| try { localStorage.setItem(prefix+space,value) } catch {} | frontend/conflict-deferral.js:25 |
| try { localStorage.removeItem(prefix+space) } catch {} | frontend/conflict-deferral.js:31 |
| try { expanded=localStorage.getItem('videron.note-details.v1')==='open' } catch {} | frontend/editor.js:219 |
| try { localStorage.setItem('videron.note-details.v1',expanded?'open':'closed') } catch {} | frontend/editor.js:229 |
| const saved = JSON.parse(localStorage.getItem(storageKey)); | frontend/folder-preferences.js:12 |
| if (views.size) localStorage.setItem(storageKey,JSON.stringify([...views.values()])); | frontend/folder-preferences.js:24 |
| else localStorage.removeItem(storageKey); | frontend/folder-preferences.js:25 |
| preferred = canonicalLocale(localStorage.getItem(preferenceKey)) \|\| 'ru'; | frontend/i18n.js:8 |
| localStorage.setItem(preferenceKey, locale); | frontend/i18n.js:104 |
| try{localStorage.setItem(keyPrefix+space,JSON.stringify(last))}catch{} | frontend/map-camera-memory.js:16 |
| const stored=JSON.parse(localStorage.getItem(keyPrefix+space)); | frontend/map-camera-memory.js:22 |
| try{localStorage.removeItem(keyPrefix+id)}catch{} | frontend/map-camera-memory.js:36 |
| try { lastAddress = endpoint(localStorage.getItem(preferenceKey)) } catch {} | frontend/server-address.js:17 |
| try { localStorage.setItem(preferenceKey,next) } catch {} | frontend/server-address.js:26 |
| const stored = Number(localStorage.getItem(storageKey)); | frontend/sidebar-width.js:9 |
| try { localStorage.setItem(storageKey, String(width)); } catch {} | frontend/sidebar-width.js:25 |
| try { localStorage.setItem('videron.theme.v1', mode); } catch {} | frontend/theme.js:45 |
| const saved = localStorage.getItem(noteUnlockDurationKey) | frontend/vault-ui.js:233 |
| try { localStorage.setItem(noteUnlockDurationKey, selectedDuration) } catch {} | frontend/vault-ui.js:452 |
| try { return voiceSettings(JSON.parse(localStorage.getItem(preferenceKey))); } | frontend/voice-capture.js:20 |
| try { localStorage.setItem(preferenceKey, JSON.stringify(settings)); } catch { /* Use the system default if preferences are unavailable. */ } | frontend/voice-capture.js:26 |
