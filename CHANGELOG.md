# Changelog

## [0.32.0](https://github.com/ariso-ai/oats/compare/v0.31.0...v0.32.0) (2027-01-02)


### Features

* refresh a Local recording's AI notes at every checkpoint ([b747564](https://github.com/ariso-ai/oats/commit/b7475647ab0917ec146eedfe3c03b2b559029e4b))
* refresh a Local recording's AI notes at every checkpoint ([1de4009](https://github.com/ariso-ai/oats/commit/1de4009a9b0183a31a434596850a3d06157e45a6)), refs [#123](https://github.com/ariso-ai/oats/issues/123)
* **settings:** switch Ariso workspace ([1905067](https://github.com/ariso-ai/oats/commit/1905067545b7077634e5147ba186e007820a9c3a))
* **settings:** switch Ariso workspace ([5545f8b](https://github.com/ariso-ai/oats/commit/5545f8b58f2d7b9051432cf08d9d04932c3651d4)), refs [#537](https://github.com/ariso-ai/oats/issues/537)


### Bug Fixes

* **library:** limit meetings and todos to the current workspace ([2bf865b](https://github.com/ariso-ai/oats/commit/2bf865b1e45224b14ae2f20e4080dce6a9f904f5))
* name the model in Settings Delete/Install button labels ([96ccaf9](https://github.com/ariso-ai/oats/commit/96ccaf98d7e1b24122158f79e9ed3df3493a19ff))
* name the model in Settings Delete/Install button labels ([348421e](https://github.com/ariso-ai/oats/commit/348421ed769fa5784b0f0f0e9fd66ce0b60b650e)), refs [#584](https://github.com/ariso-ai/oats/issues/584)
* **settings:** survive a torn settings.json write ([f86668e](https://github.com/ariso-ai/oats/commit/f86668e9440255baeacfd4572f0384be358e4aa0))
* **settings:** survive a torn settings.json write ([e3ea5c0](https://github.com/ariso-ai/oats/commit/e3ea5c0ae45223f7e2b169a10c6c2dc3e257210c)), refs [#550](https://github.com/ariso-ai/oats/issues/550)
* **windows:** build the loopback format with the windows crate ([2da0083](https://github.com/ariso-ai/oats/commit/2da008348a082c4c4d1ef23e4122286adfc947dd))

## [0.31.0](https://github.com/ariso-ai/oats/compare/v0.30.0...v0.31.0) (2026-12-31)


### Features

* **settings:** list TinyASR as a local speech model ([ad5bce6](https://github.com/ariso-ai/oats/commit/ad5bce6c4444fa1ad8502195e52c8f90d6be44ef))
* **stt:** add TinyASR (en-ru-uk) as an optional local speech model on macOS ([eb10531](https://github.com/ariso-ai/oats/commit/eb1053166c7a305d099144f7b7f5b20854e17cd7))
* **stt:** register TinyASR en-ru-uk speech model on the host ([6456e5c](https://github.com/ariso-ai/oats/commit/6456e5c791f7ae3c007665f1907045dbd996ae13))
* **stt:** TinyASR engine in the macOS sidecar ([b68fd4d](https://github.com/ariso-ai/oats/commit/b68fd4dfe04a4079dd80e0db7a82fe515940fcd6))


### Bug Fixes

* discard stale mic-monitor start decisions after the call changes ([b11a525](https://github.com/ariso-ai/oats/commit/b11a5253a02ef758aeaeb98835b53a2399a9a20a))
* discard stale mic-monitor start decisions after the call changes ([f5249d5](https://github.com/ariso-ai/oats/commit/f5249d57c8a43524733c307338edde825897cfcf)), refs [#526](https://github.com/ariso-ai/oats/issues/526)
* don't send lone noise blips to the live transcript model ([2361903](https://github.com/ariso-ai/oats/commit/2361903f465367e32801ef212583c4dc8c7b9673))
* don't send lone noise blips to the live transcript model ([563c841](https://github.com/ariso-ai/oats/commit/563c8411357bbd9e71e5f77b06572a63196ae83f)), refs [#562](https://github.com/ariso-ai/oats/issues/562)
* honour a Record click after the call goes stale ([73a62a7](https://github.com/ariso-ai/oats/commit/73a62a713488fb2fb44c9cd30529d816488ee0be))
* honour a Record click after the call goes stale ([65c06ca](https://github.com/ariso-ai/oats/commit/65c06cacbb37633952211c19c9fc1cf2bd5b2845))
* ignore auto-record stop during a manual recording ([efd8d1a](https://github.com/ariso-ai/oats/commit/efd8d1a5075b5ad78635fd246442829f003802f2))
* keep auto-record stop that arrives during recorder startup ([9c36bfb](https://github.com/ariso-ai/oats/commit/9c36bfb2fc13d0edd867443bb5cc2a4bb680a93b))
* keep auto-record stop that arrives during recorder startup ([fd25b10](https://github.com/ariso-ai/oats/commit/fd25b10315593211fc12daa5a67390691d225a6a)), refs [#549](https://github.com/ariso-ai/oats/issues/549)
* keep quiet speech beside a loud click in the live transcript ([50b03c5](https://github.com/ariso-ai/oats/commit/50b03c5ab5d31565873aeec4162bb5e9b9e4e338))
* **settings:** shorten the TinyASR row name to fit its column ([8bf2434](https://github.com/ariso-ai/oats/commit/8bf2434bdd9c46ddde7459604ce5834f9f0434ba))
* **settings:** stop long model names running under the type icon ([7b3dbf5](https://github.com/ariso-ai/oats/commit/7b3dbf5c1becb46e74e42b3b39652315bdd62d47))
* **stt:** TinyASR review follow-ups ([ab17a99](https://github.com/ariso-ai/oats/commit/ab17a9995e11c6964c583c66578fa4172c280f44))
* **windows:** re-pin NSIS template patch to Tauri CLI 2.13.1 ([a5b3382](https://github.com/ariso-ai/oats/commit/a5b338246b05d77234210665014063f7af736fe3))
* **windows:** re-pin NSIS template patch to Tauri CLI 2.13.1 ([4288b22](https://github.com/ariso-ai/oats/commit/4288b22cd7496db07f0e5204cfd663fb6857fb0b)), refs [#518](https://github.com/ariso-ai/oats/issues/518)

## [0.30.0](https://github.com/ariso-ai/oats/compare/v0.29.0...v0.30.0) (2026-12-25)


### Features

* add Transcript settings for live text and translation ([7b0cad1](https://github.com/ariso-ai/oats/commit/7b0cad11671eb0d40e0f61415ed6ed145e9ebbd5))
* add Transcript settings for live text and translation ([50babfb](https://github.com/ariso-ai/oats/commit/50babfb62ad5f36c39a682a14d359ee9724b9e95))
* align transcript translations with the spoken words ([9efca8d](https://github.com/ariso-ai/oats/commit/9efca8de7c1e39597bcd690a082280848b5b51e2))
* move the transcript language menu into the tab row ([7a2d675](https://github.com/ariso-ai/oats/commit/7a2d67594f2ff6cb20445b3095810c1352c100db))
* require Apple Intelligence for transcript translation ([3467651](https://github.com/ariso-ai/oats/commit/3467651ef8a6b310dc1798e1022715b7381634f7))
* set transcript translations apart from the original ([f8d921a](https://github.com/ariso-ai/oats/commit/f8d921af8067ad108c3c74a077ec5e9ef6395ce7))
* stream a live transcript while recording with a local speech model ([fadbad5](https://github.com/ariso-ai/oats/commit/fadbad55b9cb8ae1e9467841773dc65b8f797075))
* stream a live transcript while recording with a local speech model ([e21c224](https://github.com/ariso-ai/oats/commit/e21c224f17000121f7df8c790fcdd99b172d41f0))
* **theme:** Appearance setting with a native macOS theme ([ecd1c8f](https://github.com/ariso-ai/oats/commit/ecd1c8f291d68f48f9075444bca8e2c010470f1c))


### Bug Fixes

* **ci:** match CodeRabbit's icon severity badges in apply-fixes ([dc56333](https://github.com/ariso-ai/oats/commit/dc56333a82a894185c577d98ab80c8e7e3eaf4d1))
* **ci:** match CodeRabbit's icon severity badges in apply-fixes ([197bd89](https://github.com/ariso-ai/oats/commit/197bd893783e68f103bb539d66a02bb0e46cfe31))
* **deps:** bump zip to 9.0.5 (GHSA-m665-v7pm-7grj) ([c6d081c](https://github.com/ariso-ai/oats/commit/c6d081cf3abd5e4d7f944418e293308d7509b109))
* **deps:** bump zip to 9.0.5 (GHSA-m665-v7pm-7grj) ([729826a](https://github.com/ariso-ai/oats/commit/729826a67c4f22881c0a2541526167ac674cb7a9))
* keep the Transcript tab open and the tab row still while recording ([4c7e6c8](https://github.com/ariso-ai/oats/commit/4c7e6c8e8c453aba41405478424c3f2a8cf8b66b))
* **theme:** apply CodeRabbit review on [#538](https://github.com/ariso-ai/oats/issues/538) ([cf52898](https://github.com/ariso-ai/oats/commit/cf52898a1083fa3707f087987fabb52386413eee))
* **theme:** don't hold timed prompts' mount on the theme read ([71790dc](https://github.com/ariso-ai/oats/commit/71790dca7489a106e81bf366e651a09b5efd253f))
* **theme:** Finder-style gray Start recording button under macOS ([b2a71a7](https://github.com/ariso-ai/oats/commit/b2a71a7c9c6a960ed4b275f11d8c1db9e0b39b1a))
* **theme:** readable 11px status text in macOS light Settings ([b2a6171](https://github.com/ariso-ai/oats/commit/b2a61711667510f50bdf47ecdc4d08f9ba222cba))
* **theme:** reconcile the theme picker with the last saved theme ([1e7aa9c](https://github.com/ariso-ai/oats/commit/1e7aa9ccf0bedce009aa0b26c283d20ad5b3e5ec))
* **windows:** wrap wasapi deinitialize in unsafe for wasapi 0.28 ([2bcf0a4](https://github.com/ariso-ai/oats/commit/2bcf0a47597e68f162133ddc23e3975854a94906))

## [0.29.0](https://github.com/ariso-ai/oats/compare/v0.28.0...v0.29.0) (2026-11-29)


### Features

* add Open in Ariso button to meeting notes page ([54e9e2f](https://github.com/ariso-ai/oats/commit/54e9e2fab76769f6724ef300ed833e4f015750c7))
* add Open in Ariso button to the meeting notes page ([53e29b3](https://github.com/ariso-ai/oats/commit/53e29b3ed467da4f9f1a48889f84442ce5de64c0))
* skip the record countdown when Ari is joining or in the meeting ([691eccd](https://github.com/ariso-ai/oats/commit/691eccd659854ba01cff8477f6511c728d68c938))
* skip the record countdown when Ari is joining or in the meeting ([6eb9401](https://github.com/ariso-ai/oats/commit/6eb9401f590b08f47746d342c33eace291f873a3))


### Bug Fixes

* add a Windows system-audio signal for auto-detection ([b8ffe35](https://github.com/ariso-ai/oats/commit/b8ffe35c6b3be4f8028f138a87208dd95a206c1c))
* background local transcription for append recordings ([#521](https://github.com/ariso-ai/oats/issues/521)) ([7ddbba1](https://github.com/ariso-ai/oats/commit/7ddbba1d0f4521bf984187c6f043bee749fe0fb7))
* background local transcription for fresh recordings ([#521](https://github.com/ariso-ai/oats/issues/521)) ([56320a5](https://github.com/ariso-ai/oats/commit/56320a5a9edc7756d2d17fc7124253a6525318e1))
* background local transcription so the next recording isn't blocked ([82b0a87](https://github.com/ariso-ai/oats/commit/82b0a877442627efb022963aecd7fcad9815fceb))
* don't block finalize on a target's in-flight background append ([#521](https://github.com/ariso-ai/oats/issues/521)) ([e96d89a](https://github.com/ariso-ai/oats/commit/e96d89a0eef5b00957ae494677e313d6eb30d677))
* keep the Ari notice from letting a stale prompt record ([469f7ec](https://github.com/ariso-ai/oats/commit/469f7ec8700d02e63557be8b31eb4cb130a2100c))
* only close the meeting-prompt window the closer still owns ([332b64c](https://github.com/ariso-ai/oats/commit/332b64c6c28b043854bc0cc135b365dcdbba79e8))
* open Ariso meeting notes by short code and surface open failures ([533d3f5](https://github.com/ariso-ai/oats/commit/533d3f50c6723d29488b91c008fe1ab4fce3c932))
* **transcribe:** auto-resume an append clip when the local model is missing ([dc4e556](https://github.com/ariso-ai/oats/commit/dc4e5560e0f3b156ffa236781a7fbfdd951b01eb))
* **windows:** pass Direction::Render by value for wasapi 0.27 ([9abb858](https://github.com/ariso-ai/oats/commit/9abb85896d0265b246732e78833120198c57a85b))
* **windows:** pass wasapi enums by value for 0.27 API ([39a8b33](https://github.com/ariso-ai/oats/commit/39a8b335ac59f317196373b29a5938a4a02324b7))

## [0.28.0](https://github.com/ariso-ai/oats/compare/v0.27.0...v0.28.0) (2026-11-10)


### Features

* **library:** add Download Audio button for local recordings ([455f5f1](https://github.com/ariso-ai/oats/commit/455f5f16e647c634915c211a812e784113ebddec))
* **library:** add Download Audio button for local recordings ([3eba63e](https://github.com/ariso-ai/oats/commit/3eba63e579ab558522cfa34d602eac0eabd4bee9))
* **todos:** new todos view ([7e5798c](https://github.com/ariso-ai/oats/commit/7e5798c4da2348a7c876eaf11cc54e4229cabb69))
* **todos:** Todos view in the Library detail pane ([aa710bd](https://github.com/ariso-ai/oats/commit/aa710bd6afb88e9f3ae46417dee98ead76c639b7))


### Bug Fixes

* **library:** leave the Todos tab when showing a meeting ([028ddfb](https://github.com/ariso-ai/oats/commit/028ddfbf7eee3d46b08ffd2b418e766b8a62f47a))

## [0.27.0](https://github.com/ariso-ai/oats/compare/v0.26.1...v0.27.0) (2026-10-30)


### Features

* add per-recording upload and delete controls to pending uploads ([f8583eb](https://github.com/ariso-ai/oats/commit/f8583ebb0fc8644c543f2b50ab1b168458f44d3c))


### Bug Fixes

* don't repeat prep notifications after oats restarts ([995cee9](https://github.com/ariso-ai/oats/commit/995cee907e66273bf5279a2a6b67f58f7870d25a))
* drop the "Transcript failed" chip label on the Transcript tab ([7ca74b3](https://github.com/ariso-ai/oats/commit/7ca74b3ccdc15fe5daf429c678a91a1b18c2d89b))
* require both system audio and mic activity for auto-detection ([2f7b0d6](https://github.com/ariso-ai/oats/commit/2f7b0d68ca6deac82a611f0dbf62752dbbd2c76c))
* require both system audio and mic activity for auto-detection ([2b4daaa](https://github.com/ariso-ai/oats/commit/2b4daaaa436cb6e7d1b0a0c8fdd146e30c46a017)), closes [#485](https://github.com/ariso-ai/oats/issues/485)
* retry focusing the Meetings window after tray-menu dismissal ([5f92962](https://github.com/ariso-ai/oats/commit/5f929625749045ed88a09c0630f8d09799e8fe52))
* retry focusing the Meetings window after tray-menu dismissal ([dcf783d](https://github.com/ariso-ai/oats/commit/dcf783dd939cabfe6cc9b5c9f11ddf31cf645e71)), closes [#483](https://github.com/ariso-ai/oats/issues/483)
* scope the system-audio requirement to macOS for now ([d6ada60](https://github.com/ariso-ai/oats/commit/d6ada60fd41e7fd46db19eaf2523c5feb672ebbe))
* show meeting prep notifications whatever the Ariso delivery setting ([b28786c](https://github.com/ariso-ai/oats/commit/b28786cee6f71181dc74f1d195d86058cdd0664f))
* show prep notifications whatever the Ariso delivery setting ([2a393b0](https://github.com/ariso-ai/oats/commit/2a393b0f19f648a33a3067699f2dc86fbcd54665))
* show the server's transcription failure reason for cloud meetings ([91a0efc](https://github.com/ariso-ai/oats/commit/91a0efc5a2d158f5518d83c014187eacf8a78e24))
* show transcription failures in the Transcript tab, beside the audio ([e955059](https://github.com/ariso-ai/oats/commit/e9550591bb22427f3a990b39674626d6ca84d8bd))
* surface local transcription failure detail in the Transcript tab ([4e273f7](https://github.com/ariso-ai/oats/commit/4e273f7313b6fbf8d10314662edd0a043e8937fe))
* surface local transcription failure detail in the Transcript tab ([0cd42b9](https://github.com/ariso-ai/oats/commit/0cd42b96e3bce44bd22a2334ca70868aa89eec68)), closes [#479](https://github.com/ariso-ai/oats/issues/479)

## [0.26.1](https://github.com/ariso-ai/oats/compare/v0.26.0...v0.26.1) (2026-10-07)


### Bug Fixes

* **library:** hide pending-uploads box on the local backend ([ec31413](https://github.com/ariso-ai/oats/commit/ec314133708ea02c9efc9f71db32fa5798294285))
* **library:** hide pending-uploads box on the local backend ([388325c](https://github.com/ariso-ai/oats/commit/388325cce4c0714521cf005d9b50950400fc1544))
* **upload:** tag uploaded recordings with metadata source "oats" ([418c088](https://github.com/ariso-ai/oats/commit/418c0883b9d5d24359e183981402ff7a81b9ab75))
* **upload:** tag uploaded recordings with metadata source "oats" ([278fd9a](https://github.com/ariso-ai/oats/commit/278fd9a4bf084ea20562ace6350099aa6ece5703))

## [0.26.0](https://github.com/ariso-ai/oats/compare/v0.25.0...v0.26.0) (2026-09-30)


### Features

* **ariso-stt:** Qwen3-ASR transcription with forced-aligned word timings ([39f91c4](https://github.com/ariso-ai/oats/commit/39f91c4e1a3e8248ad6b1581e5292e6869fa765c))
* auto-resume pending recordings once their model finishes downloading ([565d985](https://github.com/ariso-ai/oats/commit/565d9856b9be4e52422729583d71a720bc5682b7))
* auto-resume pending recordings once their model finishes downloading ([fa46b72](https://github.com/ariso-ai/oats/commit/fa46b7251560bad4eb9b1c5a90de1d47e2dcfd15))
* **credentials:** add JSON key-map helpers for the consolidated keychain item ([adb618e](https://github.com/ariso-ai/oats/commit/adb618e621a66ef1966384f3479a902aa328d65c))
* **credentials:** consolidate per-provider keychain items into one ([2f624e2](https://github.com/ariso-ai/oats/commit/2f624e20418aab9e53a64dd8e66da0960d2452bd))
* **credentials:** migrate legacy per-provider keychain items on startup ([1945dc6](https://github.com/ariso-ai/oats/commit/1945dc64324ecf1f212f7c6a12134c47dbfb52f4))
* **credentials:** store all remote-model API keys in one macOS Keychain item ([e4fb8ef](https://github.com/ariso-ai/oats/commit/e4fb8efcf72383a491503fc41b23654cbb6d7870))
* **credentials:** store an optional API key for the custom endpoint ([4b36390](https://github.com/ariso-ai/oats/commit/4b36390218eac8b3e1c7771d16ccefb8971b8411))
* **LibraryView:** show a distinct, unbounded row label while pending on a model ([73bd26b](https://github.com/ariso-ai/oats/commit/73bd26b047a342eab406f5b0976c747070cd1a9b))
* **LibraryView:** show a distinct, unbounded row label while pending on a model ([e5c5974](https://github.com/ariso-ai/oats/commit/e5c59747c131c9c92fce844ef3fa7047a7a8477e))
* **MeetingDetailView:** show a pending-on-model chip, no Retry ([46985a4](https://github.com/ariso-ai/oats/commit/46985a4c5c201aa43833269507a4e6720dd653f8))
* **MeetingDetailView:** show a pending-on-model chip, no Retry ([28e2433](https://github.com/ariso-ai/oats/commit/28e2433b675cd60fcdd90e0a40dd68771d821896))
* **model-catalog:** add the custom endpoint row ([9d65398](https://github.com/ariso-ai/oats/commit/9d653983729302dda7d66d56143cd8edf2c1a599))
* **notes-model:** add the Custom endpoint variant and its validation ([7c27b0b](https://github.com/ariso-ai/oats/commit/7c27b0bd93dcebc7eddd8d45a46f2e777b873f3a))
* **notes-models:** add the custom endpoint kind ([a743f41](https://github.com/ariso-ai/oats/commit/a743f41cb91d24b803c9417639204af0839524ad))
* **notes:** generate notes with a remote model, and record which wrote them ([6081faa](https://github.com/ariso-ai/oats/commit/6081faa06015aa0ef11163e3f8c85d048bc7d671))
* **notes:** generate notes with a remote model, and record which wrote them ([a2cd6b1](https://github.com/ariso-ai/oats/commit/a2cd6b1bc321fc613e492904a2112141f18e17ff))
* **notes:** resolve the custom endpoint's model from the server ([e8863c9](https://github.com/ariso-ai/oats/commit/e8863c9d3198f306b19a91153022ae0160990426))
* **remote-notes:** add a Test Connection command for the custom endpoint ([cb619e0](https://github.com/ariso-ai/oats/commit/cb619e0f5568f77112fa238e0a394963365293ce))
* **remote-notes:** call a user-configured OpenAI-compatible endpoint ([b2e9f57](https://github.com/ariso-ai/oats/commit/b2e9f57eb07a2ad0875e45a976d1b07d35c3645d))
* **settings:** add a custom OpenAI-compatible LLM endpoint for notes ([d1107ed](https://github.com/ariso-ai/oats/commit/d1107ed639f488432a0673763c353ca23985cf79))
* **settings:** add the custom endpoint form with test connection ([6401822](https://github.com/ariso-ai/oats/commit/640182279acc2a8db4bf7c99c10d1b410c611815))
* **settings:** edit, remove, and select the custom endpoint ([ee1765a](https://github.com/ariso-ai/oats/commit/ee1765a47944976099a6980f17ae6f632d34c95b))
* **settings:** let the model list's scrollbar be dragged ([efcc47a](https://github.com/ariso-ai/oats/commit/efcc47a232bfc12d388d4c07c2003f43c715385f))
* **settings:** load the custom endpoint's state into the model catalog ([3ee5d53](https://github.com/ariso-ai/oats/commit/3ee5d53599701fc85cf6c4c0d37069060aa491aa))
* **settings:** Qwen3-ASR speech row with per-model install and remove ([ef706a7](https://github.com/ariso-ai/oats/commit/ef706a79a603204e5f02de8af632b48eec8ceb98))
* **settings:** redesign models configuration for model selection ([10b732e](https://github.com/ariso-ai/oats/commit/10b732ec6e0b547c77d3ed608aa88347a0f79ae9))
* **settings:** redesign models configuration for model selection ([cd2d01c](https://github.com/ariso-ai/oats/commit/cd2d01c997fc465875975fa5b5dd33e906960fe5))
* **settings:** store remote model API keys in the OS keychain ([011889e](https://github.com/ariso-ai/oats/commit/011889e47999cf117b4a09950bc448645e1342eb))
* **settings:** store remote model API keys in the OS keychain ([7be0d90](https://github.com/ariso-ai/oats/commit/7be0d9061e7024935416ca7b4b02a6a99abd8f44))
* **settings:** tweak models section ([017d082](https://github.com/ariso-ai/oats/commit/017d082ff6e4e946349e6b6c2c4cca1c439c3d63))
* start local recording instantly instead of blocking on model downloads ([7dd66be](https://github.com/ariso-ai/oats/commit/7dd66be35bafcd21dba0de5b316766e463265593))
* stop blocking local recording on missing on-device models ([9129acf](https://github.com/ariso-ai/oats/commit/9129acf40b95dee9d5a5e739293049be3d7f81be))
* stop blocking local recording on missing on-device models ([8f6501c](https://github.com/ariso-ai/oats/commit/8f6501c917de1bc5c3feb6f68365726f19884ff3))
* **storage:** add PendingModels/PendingModel status variants ([edca4f6](https://github.com/ariso-ai/oats/commit/edca4f601ed7eb43dc2618b8962ad737dfa53a90))
* **storage:** add PendingModels/PendingModel status variants ([780ab38](https://github.com/ariso-ai/oats/commit/780ab38735bcf6c80218e58f98d6d63382e892ea))
* **stt:** closed speech-model registry with persisted selection ([0ae6901](https://github.com/ariso-ai/oats/commit/0ae6901bc69c2fb1b6de4c7617270a142e915b61))
* **stt:** pass the selected speech model to the sidecar ([9d9add5](https://github.com/ariso-ai/oats/commit/9d9add5b55715ba094bf846937b24b4c5da7fc01))
* **stt:** per-model speech install, readiness, size and delete ([ca6cb5a](https://github.com/ariso-ai/oats/commit/ca6cb5a9ad57e913c208e6f331deb3fb87ca7e0b))
* **stt:** Qwen3-ASR as a selectable on-device speech model ([5a7203b](https://github.com/ariso-ai/oats/commit/5a7203bfc5a2210fa27a88ce44eebf2f84bd807d))
* **tauri.ts:** add pending-models/pending-model to the local status types ([4081140](https://github.com/ariso-ai/oats/commit/40811408882631e28d284cad1a90ed82f7bdefc3))
* **tauri.ts:** add pending-models/pending-model to the local status types ([d142b8d](https://github.com/ariso-ai/oats/commit/d142b8d1a32e52023179374c3d99603dbc29de5a))
* **tauri:** add wrappers for the custom endpoint commands ([56a84ee](https://github.com/ariso-ai/oats/commit/56a84eefe0aec7dd3a79ba46d3933ca5a66bb3cb))
* **transcribe:** generate notes through a configured custom endpoint ([97cf982](https://github.com/ariso-ai/oats/commit/97cf98261f977a4d164c8fa2a5fceab357ca1226))
* **transcribe:** reclassify missing-model failures as pending, not failed ([6aaedd5](https://github.com/ariso-ai/oats/commit/6aaedd576f4b88f4daa456d7f4429c59282148fa))
* **transcribe:** reclassify missing-model failures as pending, not failed ([83353a3](https://github.com/ariso-ai/oats/commit/83353a3f242a624bc989965bc29ebdb68fa140b7))
* **useLocalRecordingProgress:** add pending-models/notes-pending-model stages ([afd36a7](https://github.com/ariso-ai/oats/commit/afd36a704566599f9729c2889938807131f0fd87))
* **useLocalRecordingProgress:** add pending-models/notes-pending-model stages ([8b4bc9c](https://github.com/ariso-ai/oats/commit/8b4bc9c950c3a9abaffebe4dfee3785bd3962a03))


### Bug Fixes

* **ariso-stt:** keep Qwen3 words that fall between diarization turns ([83b87d7](https://github.com/ariso-ai/oats/commit/83b87d7cee0b6cc53296d6032d3d20c4420b9bea))
* **ariso-stt:** never drop Qwen3 text or audible audio silently ([8fb7251](https://github.com/ariso-ai/oats/commit/8fb725191aebea4ec03e58a94381cc4fe79bdc8e))
* **ariso-stt:** stop Qwen3 decode loops from silently dropping speech ([2db6ba6](https://github.com/ariso-ai/oats/commit/2db6ba64f1920e33187708ab07376db8ae522c17))
* close speaker-rename revert race with an in-flight clip append ([30ab18c](https://github.com/ariso-ai/oats/commit/30ab18cc28577ea3b62989bb81355e014a4d8c53))
* close speaker-rename revert race with an in-flight clip append ([41a35d3](https://github.com/ariso-ai/oats/commit/41a35d3b5d6cb9a51098574c87274a381236f29f)), closes [#420](https://github.com/ariso-ai/oats/issues/420)
* correct custom-endpoint review findings (hint, disclosure, dead code, URL normalization) ([6f2c3e1](https://github.com/ariso-ai/oats/commit/6f2c3e19c1fb25daf0e4afedab46f5d464b85cbe))
* **credentials:** defer legacy keychain item deletion until migration write succeeds ([7e1964e](https://github.com/ariso-ai/oats/commit/7e1964e1a40340454d760a15cac7db19bc092522))
* **credentials:** enforce Windows Credential Manager's size cap on the combined API-key item ([926ac1f](https://github.com/ariso-ai/oats/commit/926ac1fd998e1d896143f129d9e071361c9bc2ae))
* **credentials:** enforce Windows Credential Manager's size cap on the combined key item ([ec23aa8](https://github.com/ariso-ai/oats/commit/ec23aa8734f7f47b9be3fd71c33efeaf83294cdb))
* **notes:** give the remote prompt the note format the vault renders ([868aef8](https://github.com/ariso-ai/oats/commit/868aef8bac805113b7955b31e86a11b8b3b367db))
* **notes:** only treat a missing LLM as pending for on-device notes ([d61fb9c](https://github.com/ariso-ai/oats/commit/d61fb9cbb4451e3335478e04577bedcdfca091b7))
* **notes:** only treat a missing LLM as pending for on-device notes ([170081f](https://github.com/ariso-ai/oats/commit/170081fc9622cbe456e3cb96c7c55d8e1ee13ab0))
* **notes:** surface custom endpoint errors and normalize test-connection inputs ([18e96b1](https://github.com/ariso-ai/oats/commit/18e96b15c5e33d6273f186828592b7219d1e4a06))
* **notes:** turn thinking off for custom endpoint requests ([e7fd398](https://github.com/ariso-ai/oats/commit/e7fd3988003998147148048c8c4c9a78b7e16aee))
* resolve the recordings root, not the models root, for auto-resume scans ([5dfd78b](https://github.com/ariso-ai/oats/commit/5dfd78bb66d3da19d2a77bb7efbd57a01c5af88a))
* resolve the recordings root, not the models root, for auto-resume scans ([6c8797a](https://github.com/ariso-ai/oats/commit/6c8797a07452bfc52bca56353c28ec467b596b19))
* **settings:** Add/Remove API key buttons with plus/minus icons and a removal confirmation ([d3caf5d](https://github.com/ariso-ai/oats/commit/d3caf5d6644454e426d7a4391bcd2f2f7b879fbf))
* **settings:** correct the size of settings window ([d7646fa](https://github.com/ariso-ai/oats/commit/d7646fa960f3eaeacd20659523b5fdd0050a05e1))
* **settings:** fall back to the other installed speech model on remove ([7fa0299](https://github.com/ariso-ai/oats/commit/7fa02996a225afd1874970965259ea97b0b75d57))
* **settings:** keep the model list's thumb inside its track ([bdd2b72](https://github.com/ariso-ai/oats/commit/bdd2b723eceb7cde30ebf03f2c85b2e1121ef62e))
* **settings:** pin the model list's scrollbar to the list's right edge ([c3908d6](https://github.com/ariso-ai/oats/commit/c3908d630ae4d7e8ce8b154ebbb2400118084ec8))
* **settings:** plus/minus API key buttons with a removal confirmation ([acb1c60](https://github.com/ariso-ai/oats/commit/acb1c608724eae46aeeb522191be3e400b31789b)), closes [#440](https://github.com/ariso-ai/oats/issues/440)
* **settings:** stop the list's bottom edge clipping the model tooltip ([eabaa93](https://github.com/ariso-ai/oats/commit/eabaa936a54e13ba8fdea6e5a2962259929d5045))
* **settings:** use plug icons for provider connect/disconnect ([816ebf5](https://github.com/ariso-ai/oats/commit/816ebf5bb081933d7361b4ee3ae1314a666321d8))
* **stt:** pin one speech model per transcription and recording ([168c4c6](https://github.com/ariso-ai/oats/commit/168c4c603aa03f30a85ea2931afd0728bcc320ac))

## [0.25.0](https://github.com/ariso-ai/oats/compare/v0.24.0...v0.25.0) (2026-09-19)


### Features

* add local speaker rename commands ([2c342a7](https://github.com/ariso-ai/oats/commit/2c342a74db792d4680332411dad20c8a7502ea61))
* add local speaker rename composable ([cf0fea7](https://github.com/ariso-ai/oats/commit/cf0fea7c459e01fb9e28f795336f7f813dddbf7e))
* checkpoint a local recording every 5 minutes of captured audio ([5d60ea3](https://github.com/ariso-ai/oats/commit/5d60ea320c9794b0dfc24ef3e0bada204b9fe411))
* derive mp3 chunk duration from frame headers ([2cee0ad](https://github.com/ariso-ai/oats/commit/2cee0ada11f366e7b8eb7a574d0d5fce5fb30bae))
* drop preview state when finalize rewrites the recording ([2eaa292](https://github.com/ariso-ai/oats/commit/2eaa2922f0a9da07b7765ede0487ba247880d088))
* expose boundary-aligned encoded-audio slices from useRecorder ([6fe5f9c](https://github.com/ariso-ai/oats/commit/6fe5f9c2f1e6778dd5b5d2cfdd542f04ad8028c8))
* expose local speakers on the meeting detail ([07efa20](https://github.com/ariso-ai/oats/commit/07efa20db4daeb3c2135738f920e7879005e4e2e))
* expose local_checkpoint_recording over the raw IPC body ([c3dd949](https://github.com/ariso-ai/oats/commit/c3dd949075aceb83d8a61239a89deedb8ed6c55a))
* incremental local transcript checkpointing ([#123](https://github.com/ariso-ai/oats/issues/123)) ([dc75095](https://github.com/ariso-ai/oats/commit/dc750957559d70da46ea549341274eec4898231f))
* merge each checkpoint's chunk into the preview transcript ([23715cb](https://github.com/ariso-ai/oats/commit/23715cb6404c5042f557821ba03fc3fd390b0df1))
* persist checkpoint audio for an in-progress local recording ([50f4ab0](https://github.com/ariso-ai/oats/commit/50f4ab0eebf7ca67a79ef455345dad573a9f2c3c))
* refresh an open recording's transcript and notes on each checkpoint ([025d65b](https://github.com/ariso-ai/oats/commit/025d65b32d457a3b9b02935bb266a2d48ad86928))
* rename diarized speakers on local recordings ([a86a42b](https://github.com/ariso-ai/oats/commit/a86a42bfab27770d10d7c34993fdede048273071))
* rename local speakers from the meeting detail ([cf68ad9](https://github.com/ariso-ai/oats/commit/cf68ad9788d2ab31c7bfd543aa701c449dbd1c2f))
* set the speaker label apart from its words in the transcript ([69a3916](https://github.com/ariso-ai/oats/commit/69a39164dfed3c6ac41ff1c8ddcd019e989b84a1))
* settle interrupted local recordings at startup ([c593a2e](https://github.com/ariso-ai/oats/commit/c593a2e5f89c0cc974e872e3828f8ab8f3672ec2))
* **sidecar:** add --previous-notes merge mode to the Windows notes path ([e2bd754](https://github.com/ariso-ai/oats/commit/e2bd754cc8e13c679c11ecb4dee22abd4c7d060f))
* track notes_in_progress so notes status stays truthful ([891fcbd](https://github.com/ariso-ai/oats/commit/891fcbd127dab643acbf4079cfa29cb7e3945c05))


### Bug Fixes

* add missing localSpeakers to ShareMeetingPopover's MeetingDetail fixture ([5072ec1](https://github.com/ariso-ai/oats/commit/5072ec1602dcf058c542913536f5be062bf3cd0d))
* address final review wave for local notes checkpointing ([#123](https://github.com/ariso-ai/oats/issues/123)) ([c827154](https://github.com/ariso-ai/oats/commit/c827154f2bd7055c90fab4dc4ef489cf6e9c17a7))
* apply CodeRabbit findings on local speaker rename ([fe64eb4](https://github.com/ariso-ai/oats/commit/fe64eb46fb61f2ce699640541ea399f800438571))
* close checkpoint-slice/loop contract gaps between Task 12 and 13 ([6fd10ab](https://github.com/ariso-ai/oats/commit/6fd10ab6429c8bc3dedca0eb82d37cb564d0e036))
* downmix stereo recordings to mono before handing them to FluidAudio ([4365ce4](https://github.com/ariso-ai/oats/commit/4365ce4dc484f6cf1dcddd93a6ca0273df48d7a8))
* downmix stereo recordings to mono before handing them to FluidAudio ([baba890](https://github.com/ariso-ai/oats/commit/baba89090d6c60e42b1c9c5c6cf17c0c3158ef8f)), closes [#413](https://github.com/ariso-ai/oats/issues/413)
* guard local speaker rename against a stale-recording race ([7c24f1c](https://github.com/ariso-ai/oats/commit/7c24f1cbfde1be79b7cb6ddef82a002d95571301))
* hide the speaker rename chip when a local transcript has no speech ([44fba03](https://github.com/ariso-ai/oats/commit/44fba03b407612811d321fea2c54e9b899b516ad))
* pass notes_in_progress to derive_notes_status in rename_local_speaker ([8def64c](https://github.com/ariso-ai/oats/commit/8def64c9818a5c76296320ad218f6ada47102c6c))
* pass notes_in_progress to derive_notes_status in rename_local_speaker ([22359c7](https://github.com/ariso-ai/oats/commit/22359c72dbb868d9aa542d5123c0707b219d0c07))
* refuse a local speaker rename while the pipeline still owns the files ([cc63143](https://github.com/ariso-ai/oats/commit/cc63143942916939554f3f823104d84e8b3ad128))
* render local transcripts through the Ariso transcript list ([48ede69](https://github.com/ariso-ai/oats/commit/48ede69e8b9eab627ea831c1ebea91c17e560b22))
* render local transcripts through the Ariso transcript list ([7c4f1a2](https://github.com/ariso-ai/oats/commit/7c4f1a27c19ad1a2ec555c8aea86787b31d9ab5f)), closes [#400](https://github.com/ariso-ai/oats/issues/400)
* reset the local speaker rename panel on meeting switch ([4281e41](https://github.com/ariso-ai/oats/commit/4281e4118ed42cdb7dc47da7f35655cb4654aec4))
* scope rename errors to their meeting and warn that notes go stale ([35c6d25](https://github.com/ariso-ai/oats/commit/35c6d252e3182a5c6d623c940c311da1cbc8374c))
* serialize recording writers and commit notes against fresh meta ([879c5e8](https://github.com/ariso-ai/oats/commit/879c5e837c0cd1dcb12cabbfa2f004cc50273191))

## [0.24.0](https://github.com/ariso-ai/oats/compare/v0.23.0...v0.24.0) (2026-09-13)


### Features

* **auth:** hand back to oats from the sign-in callback page ([51142b7](https://github.com/ariso-ai/oats/commit/51142b70e879450b816ca0556335cbff47a9bcae))
* customizes the greeting UX ([d1600e6](https://github.com/ariso-ai/oats/commit/d1600e667e1232fad1ab9849afd87754f620bd7d))
* **library:** brand Up Next with the Ariso organization ([3061c9c](https://github.com/ariso-ai/oats/commit/3061c9c41f4c4e2878d044d789bcbf15bf989fa6))
* **library:** discard an individual pending upload ([96bc864](https://github.com/ariso-ai/oats/commit/96bc864e4991ab5319bde1d78cba990d53b570ac))
* **library:** discard an individual pending upload ([d74ebf3](https://github.com/ariso-ai/oats/commit/d74ebf3b534014b02d4621c23e14b2679c946d89))
* make an in-progress impromptu recording discoverable and renamable ([ba4a4f7](https://github.com/ariso-ai/oats/commit/ba4a4f779a249b77d3c1435c05fa7e51bca287a1))
* **notes:** follow up, reassign, and check off Ariso action items ([266b1a1](https://github.com/ariso-ai/oats/commit/266b1a10439dd3508058d6bc11959ff08c93431e))
* **notes:** follow up, reassign, and check off Ariso action items ([2b2c038](https://github.com/ariso-ai/oats/commit/2b2c038024a0da5c1f3eb252a5e53bf4818bd64d))
* **recorder-pill:** draw the floating pill natively on macOS ([e8d5a85](https://github.com/ariso-ai/oats/commit/e8d5a856c9ad75ee2342c4727a7d0ac3ae721e06))
* **recorder-pill:** draw the floating pill natively on macOS ([#390](https://github.com/ariso-ai/oats/issues/390)) ([de5fb98](https://github.com/ariso-ai/oats/commit/de5fb987af103ad0658b7bab8787d5ceb18b42c8))
* **recorder-pill:** draw the floating pill natively on Windows ([0563012](https://github.com/ariso-ai/oats/commit/05630123f48e4935ff29e89cfdef678021da11ab))
* **recorder-pill:** draw the floating pill natively on Windows ([#390](https://github.com/ariso-ai/oats/issues/390)) ([fa30ea6](https://github.com/ariso-ai/oats/commit/fa30ea69060314f3592b71234c27b39a09816214))
* **recorder-pill:** platform-free pill layout for the Windows pill ([07b72ab](https://github.com/ariso-ai/oats/commit/07b72ab6e6761eead31cd8b3f5df40f17d22f262))


### Bug Fixes

* close the recording-identity and tray-menu races structurally ([f4ad182](https://github.com/ariso-ai/oats/commit/f4ad18238b95a63d766e08b046103666d5b5d8ae))
* keep note delete disabled while a recording is still capturing ([fbe1ce1](https://github.com/ariso-ai/oats/commit/fbe1ce12b0f7652045ca9207f5d9f0c42233b833))
* **library:** keep org branding across same-account auth changes ([552e1d1](https://github.com/ariso-ai/oats/commit/552e1d133cb321761ac4fab449ef5d9df8bac599))
* **notes:** keep the reassign menu inside the detail pane ([fee61c3](https://github.com/ariso-ai/oats/commit/fee61c3934439ca71fa1dbef9443abd104759d93))
* **notes:** read follow-up and participant bigint ids sent as strings ([9526bde](https://github.com/ariso-ai/oats/commit/9526bde48349e2d256bef15df96a4465f04a2372))
* **recorder-pill:** stop the macOS pill flapping on hover ([ad6447f](https://github.com/ariso-ai/oats/commit/ad6447fc8626aa22875520a7240dbfab93e7d6ce))
* **recorder-pill:** stop the macOS pill flapping on hover ([8d82043](https://github.com/ariso-ai/oats/commit/8d820437fe2ac7a95da01139054b81a5376652cf))

## [0.23.0](https://github.com/ariso-ai/oats/compare/v0.22.0...v0.23.0) (2026-09-11)


### Features

* add delete action for local meeting notes ([251c51c](https://github.com/ariso-ai/oats/commit/251c51cdf610355b807eb2a03ed619e8a86a1ffa))
* add delete action for local meeting notes ([9bcf3fd](https://github.com/ariso-ai/oats/commit/9bcf3fd6b5d88791114d3457162574710c46f487)), closes [#360](https://github.com/ariso-ai/oats/issues/360)
* add list_vault_tasks command for vault-derived todos ([c4537b0](https://github.com/ariso-ai/oats/commit/c4537b0e723fe9497a884db1c8ae69dfe8742efd))
* add microsoft_sign_in command and provider-neutral cancel_sign_in ([803ff81](https://github.com/ariso-ai/oats/commit/803ff814738b6c52cd94d66ee67b3deec4363b31)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **auto-record:** gate meeting detection on the Microphone toggle ([7354be3](https://github.com/ariso-ai/oats/commit/7354be39c74634fe73e7ab9fd3841004561a3f91))
* broadcast auth://changed and scope cancel_sign_in to its window ([b777614](https://github.com/ariso-ai/oats/commit/b777614827c666c65e71d2b33ad2e6fb8b69c6bb)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **library:** drop the signed-out dot from the backend indicator ([de70d1b](https://github.com/ariso-ai/oats/commit/de70d1b6b053a985af48b3b676ad408011900233)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **library:** gray the ariso.ai menu option until signed in ([8e274e4](https://github.com/ariso-ai/oats/commit/8e274e4ce7ee2d6b66df0eb0793454bd8e8ac169)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **library:** list vault Obsidian tasks in the offline Todos tab ([5b6b8bd](https://github.com/ariso-ai/oats/commit/5b6b8bd61baa1fc6d71ebae6a0900e9bf6be0c02))
* **library:** make the backend indicator a backend menu ([9a69b93](https://github.com/ariso-ai/oats/commit/9a69b9309b6adce2c462efbffb1ae674c12cd45c)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **library:** Meetings backend indicator ([#370](https://github.com/ariso-ai/oats/issues/370) part 3) ([aa256a9](https://github.com/ariso-ai/oats/commit/aa256a916be2f039e6c67836654d93226efd0a90))
* **library:** move the backend indicator next to the sidebar toggle ([29e81ca](https://github.com/ariso-ai/oats/commit/29e81ca8c20c5b1830480de3a09b5daaecb1fd03)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **library:** move the backend indicator to the bottom left, named after the backend ([0394dd5](https://github.com/ariso-ai/oats/commit/0394dd5b5b6d293bd45ea1a5c0cf4141ffaa6057)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **library:** pin the backend indicator to the window's bottom-left corner ([ba51bc4](https://github.com/ariso-ai/oats/commit/ba51bc4e8b140179be84d3502bbc19b012380811)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **library:** show the backend and sign-in state in the Meetings titlebar ([dbb2820](https://github.com/ariso-ai/oats/commit/dbb2820083d2034f0d639ddce28bd6adb8957b83)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **meeting-prompt:** lead with Dismiss when auto-record is off ([033322e](https://github.com/ariso-ai/oats/commit/033322e75917e9a502854c6f5c3b9ee12faa1e5d))
* microphone activation always creates new recording ([84b24f5](https://github.com/ariso-ai/oats/commit/84b24f5f8cf5dec4cc64b1844a2ef652f4a6c45e))
* microphone activation always creates new recording ([0c49034](https://github.com/ariso-ai/oats/commit/0c49034a522568e096ca30502fc28f1dec95cf3f))
* Microphone gates meeting detection; auto-record sets the prompt's default ([b9601f9](https://github.com/ariso-ai/oats/commit/b9601f9428b7ab822596264f410c8437ab4aa6a4))
* **notes:** hide Obsidian Tasks metadata in the in-app renderer ([2373240](https://github.com/ariso-ai/oats/commit/23732405b666ffa134f0c475247ec3d136a6c6a0))
* **notes:** surface a speechless recording as "Empty transcript" ([6638d4a](https://github.com/ariso-ai/oats/commit/6638d4a4e16b499a7ce16adbce9c98325e760c45))
* **notes:** tick local AI-notes tasks to close their todos ([64dddc4](https://github.com/ariso-ai/oats/commit/64dddc439e500b1dcaef72978cb1336ac864ad5b))
* **notes:** tick local AI-notes tasks to close their todos ([7e9614d](https://github.com/ariso-ai/oats/commit/7e9614d2a82816552a36f0dd6387cdb040a1f960))
* **onboarding:** add Sign in with Microsoft ([e75de1e](https://github.com/ariso-ai/oats/commit/e75de1e3c96c28528901f4f1cc80fc6408246a0b)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* **settings:** add Sign in with Microsoft ([e56e424](https://github.com/ariso-ai/oats/commit/e56e424ff598eaf9609c0cf7037d385cf9014958)), closes [#370](https://github.com/ariso-ai/oats/issues/370)
* sign in with Microsoft ([#370](https://github.com/ariso-ai/oats/issues/370) part 1) ([398f683](https://github.com/ariso-ai/oats/commit/398f683c4ba1e795cb642022eb2993186725df3b))
* **tray:** move the sign-in rows into Quit's section ([d1f41fb](https://github.com/ariso-ai/oats/commit/d1f41fb68778bd977ac33461d7dff641c849a564))
* **tray:** offer Sign in with Google/Microsoft while signed out ([9641cfc](https://github.com/ariso-ai/oats/commit/9641cfc2c245e1aa5427989a37c050a88633dbee))
* **tray:** Sign in with Google/Microsoft rows while signed out ([3c0ddf5](https://github.com/ariso-ai/oats/commit/3c0ddf5cba7908192eeabfe5061e010ec620f04f))
* tweak term ([01bd679](https://github.com/ariso-ai/oats/commit/01bd679cfd8bbecb2c4e86d1727d633dfcc7e6c8))
* **vault:** parse open Obsidian Tasks out of a vault note ([155a007](https://github.com/ariso-ai/oats/commit/155a0078cc58cc57d8dee5f0723cbefe61ab6af9))
* **vault:** render local action items as Obsidian Tasks checkboxes ([17fb670](https://github.com/ariso-ai/oats/commit/17fb67059bb02d07078f18dcca5fa40013ba17fc))


### Bug Fixes

* address final review findings for vault todos ([3f964f1](https://github.com/ariso-ai/oats/commit/3f964f13e9a3f14ead24d7ce144a543f16fec0c4))
* address review comments ([04290f9](https://github.com/ariso-ai/oats/commit/04290f91dd91457dcbc5d67973ef73cb653ce509))
* deliver browser-flow results only to the window that started them ([cf68f88](https://github.com/ariso-ai/oats/commit/cf68f882b7201ad143ebb238da4620307f4bfe1a))
* **library:** keep nav pill bottom-anchored on empty sidebar states ([fb99a1a](https://github.com/ariso-ai/oats/commit/fb99a1a6d47b04974effc6a1e5e937ce914d6dbf))
* **library:** keep nav pill bottom-anchored on empty sidebar states ([b6037a2](https://github.com/ariso-ai/oats/commit/b6037a270cfbf5fbd372b245e72a2fe5ce9af780)), closes [#383](https://github.com/ariso-ai/oats/issues/383)
* **library:** stop the list↔detail reload loop on an empty transcript ([5740b41](https://github.com/ariso-ai/oats/commit/5740b41b2056e5ae9a3c26b590fb211cc98993b0))
* **library:** stop the list↔detail reload loop on an empty transcript ([1dbcd1d](https://github.com/ariso-ai/oats/commit/1dbcd1df502468cba1d4a7f7d926c6ffee218d2a))
* **notes:** never generate notes from a speechless transcript ([a695546](https://github.com/ariso-ai/oats/commit/a695546ca73d4a4a6be9f7ddbc15f582f8536642))
* **notes:** never generate notes from a speechless transcript ([969eeb8](https://github.com/ariso-ai/oats/commit/969eeb822c7e866665e2894da4747618406167a0))
* **vault:** track fence delimiter and narrow placeholder heuristic ([b85293e](https://github.com/ariso-ai/oats/commit/b85293e3e7733d1ac44565ca81f0ae8d07f4183c))

## [0.22.0](https://github.com/ariso-ai/oats/compare/v0.21.0...v0.22.0) (2026-09-10)


### Features

* **library:** list meeting action items in the Todos tab ([dd2ab37](https://github.com/ariso-ai/oats/commit/dd2ab3741fc4e6397be83370728d03a593b9ba5b))


### Bug Fixes

* close the device-change gap while capture is being built ([182b0a4](https://github.com/ariso-ai/oats/commit/182b0a4260fdfe9d40a38233134520a14905de73))
* follow output device and format changes mid-recording ([8fe864b](https://github.com/ariso-ai/oats/commit/8fe864b75bbb0b76042bc0f118c11776ab17d3f4))
* resample system audio from the output device's real rate ([15a6351](https://github.com/ariso-ai/oats/commit/15a6351cf412a5dc356d728f60abe77ff9222037))

## [0.21.0](https://github.com/ariso-ai/oats/compare/v0.20.0...v0.21.0) (2026-09-03)


### Features

* add copy_recording_file command for exporting transcripts ([0ed9f74](https://github.com/ariso-ai/oats/commit/0ed9f74d709ba00938e20f39bdeb4b8b76b35c7d))
* add Download transcript button to the Transcript tab ([7499ef2](https://github.com/ariso-ai/oats/commit/7499ef243d5399adaf54d9ce87884fc8bd1d09db))
* add save-dialog wrapper, copy IPC wrapper, and export filename helpers ([da72aa5](https://github.com/ariso-ai/oats/commit/da72aa5ed94c4a8b8122cbb768bcb1c8298aa84a))
* download a local recording's transcript ([#337](https://github.com/ariso-ai/oats/issues/337)) ([8a0e997](https://github.com/ariso-ai/oats/commit/8a0e9973c10516a5d049f0d4f643fef561bda81b))


### Bug Fixes

* **ci:** repoint the e2e smoke gate at the split sidecar tree and drop wait_for ([2137f04](https://github.com/ariso-ai/oats/commit/2137f048e1437f3376b89aaf7e8ef6731ef50dd5))
* **ci:** wait for the main window, not just the socket, before asserting ([58acc1f](https://github.com/ariso-ai/oats/commit/58acc1ffce0bf87c9562aa1321c7cf936b8791ad))
* clear stale download error on click, test the real invoke error shape ([ae8b71e](https://github.com/ariso-ai/oats/commit/ae8b71e8f9fc6a6344fe4f14f99fb6aba9fb005f))
* dock the recording pill only on the meeting it was recording when it started ([1feb474](https://github.com/ariso-ai/oats/commit/1feb474cb6553c4564e381198671c3cebadc32f3))
* guard copy_recording_file against self-overwrite and vault-note paths ([9cf20b7](https://github.com/ariso-ai/oats/commit/9cf20b718e7534518ca48fb12255361db70e23b9))
* guard the transcript export against meeting switches; pin test TZ ([46d1a8f](https://github.com/ariso-ai/oats/commit/46d1a8ffd124e041cd531f50fa20ff2ee7410eca))
* never dock a recording that belongs to no meeting ([debe5ad](https://github.com/ariso-ai/oats/commit/debe5ad9a066b072494d49677cb8e174aaee003a))
* never dock a recording that belongs to no meeting ([ec87484](https://github.com/ariso-ai/oats/commit/ec8748416a0556b2e57b128d0a3272f6832ad1ad))
* report which recording blocks a new one, and in what state ([d85436d](https://github.com/ariso-ai/oats/commit/d85436d2dcfa9f4e7970a7287a04de4aa5605315))
* report which recording blocks a new one, and in what state ([57a2764](https://github.com/ariso-ai/oats/commit/57a2764d7accb01555c28a40d6b2acad7d20f991)), closes [#320](https://github.com/ariso-ai/oats/issues/320)
* reset transcript download error/state on meeting switch ([c760281](https://github.com/ariso-ai/oats/commit/c760281105ef0159321617f9969c2e5dd2a637c0))
* residual cleanups for download-local-transcript review ([3df84cb](https://github.com/ariso-ai/oats/commit/3df84cbe9e065a8c1b61f1cb248e4bcd67885b9f))
* stop the audio player overlapping Download in a narrow row ([651070e](https://github.com/ariso-ai/oats/commit/651070e32586b4a967d000bc7c1c69a40685ac1c))
* stop the overlap clip from swallowing the Play button's shadow ([3f7d2d8](https://github.com/ariso-ai/oats/commit/3f7d2d874f343d1d0cf95b29d0cdc2afea6e2c76))
* surface an error when a new recording can't start over a pending one ([cce31d4](https://github.com/ariso-ai/oats/commit/cce31d41bfc70439b796f3370b190adf5a7fb8e4))
* use the same-file crate for the export same-file guard ([d93f2ef](https://github.com/ariso-ai/oats/commit/d93f2efb2dea540b7836f7a60adaf5569cd3fad8))

## [0.20.0](https://github.com/ariso-ai/oats/compare/v0.19.1...v0.20.0) (2026-08-26)


### Features

* acquire Google Calendar via an additive second OAuth hop ([6311459](https://github.com/ariso-ai/oats/commit/6311459ca6ea0884b9eb70f6aff9098dc48ccb95))
* adjusts tray icon ([03b75d1](https://github.com/ariso-ai/oats/commit/03b75d127f24314f8e47c1b88a951abc2a9b6c8a))
* assign speakers to people on cloud audio meetings ([7bbd55d](https://github.com/ariso-ai/oats/commit/7bbd55d3eda135e43ed30a8ffc96a370eaa09714))
* assign speakers to people on cloud audio meetings ([f27aaf6](https://github.com/ariso-ai/oats/commit/f27aaf6024f087ec26661b15b2fd1ce3dc5c87b8))


### Bug Fixes

* don't let two voice samples play over each other ([7624314](https://github.com/ariso-ai/oats/commit/7624314d25fa1d7cd1289fc2513f9f1e8c0e7c54))
* give the calendar hop its own loopback success page ([e1eb077](https://github.com/ariso-ai/oats/commit/e1eb077536980a9c7697ffdf845a985bda6319fd))
* send recording audio over the raw IPC body instead of a JSON number[] ([ba13203](https://github.com/ariso-ai/oats/commit/ba1320303e38d1204222e6bca852c561c3e19ba9))
* send recording audio over the raw IPC body instead of a JSON number[] ([439e2f4](https://github.com/ariso-ai/oats/commit/439e2f4f3846e5b7c4f3422a89a1b2a77d3791a4))
* **tray:** show the color logo in the menu bar while recording ([5ff83b0](https://github.com/ariso-ai/oats/commit/5ff83b030e5a7875bb55ee7813fafeea77b925a4))
* **ui:** make the meeting picker's meetings look clickable ([835dec1](https://github.com/ariso-ai/oats/commit/835dec1fb62881f2599bf746ed27f6b4e4c2d7c6))

## [0.19.1](https://github.com/ariso-ai/oats/compare/v0.19.0...v0.19.1) (2026-08-19)


### Bug Fixes

* **ci:** don't post an empty triage comment on Task issues ([#309](https://github.com/ariso-ai/oats/issues/309)) ([848726d](https://github.com/ariso-ai/oats/commit/848726d202cac993acc549b62ec79dfc37008633))
* **ci:** gate verify-published on !cancelled() rather than always() ([4a5f068](https://github.com/ariso-ai/oats/commit/4a5f0689442c20aa97a2204f3f13ca68e33b789d))
* **ci:** publish Windows artifacts to R2 instead of silently skipping ([a4226ce](https://github.com/ariso-ai/oats/commit/a4226ceeaca67b52e06e04afb80aba788531f363))
* **ci:** publish Windows artifacts to R2 instead of silently skipping ([5fabeec](https://github.com/ariso-ai/oats/commit/5fabeecb1456c151d6aadb53279f983f002c34b1))
* **ci:** set and read issue type via REST, not gh-version-dependent flags ([#305](https://github.com/ariso-ai/oats/issues/305)) ([158931c](https://github.com/ariso-ai/oats/commit/158931c178cd62d93318b88e2c8df7704eed46f9))
* **recorder:** drop the queued re-open if the waveform label never frees ([b3d0347](https://github.com/ariso-ai/oats/commit/b3d0347ffd2024ca86c30afa8c576893c15f858e))
* **recorder:** let a pending upload hand off the recorder window ([0a035df](https://github.com/ariso-ai/oats/commit/0a035df9a9039ab1e4ccb270df9932e04840f670))
* **recorder:** let a pending upload hand off the recorder window ([#313](https://github.com/ariso-ai/oats/issues/313)) ([334bb53](https://github.com/ariso-ai/oats/commit/334bb53c33629c7cb2edeaae1682dbb84507e59c))
* send fileSize with the audio upload presign request ([11a8e39](https://github.com/ariso-ai/oats/commit/11a8e39502946039586e66cb83075de2f2c89f68))
* send fileSize with the audio upload presign request ([3573452](https://github.com/ariso-ai/oats/commit/3573452d3b94c3fd9868ef8754911c40bd92bae3)), closes [#321](https://github.com/ariso-ai/oats/issues/321)
* **ui:** make the recorder waveform actually react to audio ([598c531](https://github.com/ariso-ai/oats/commit/598c531e27ffdebbe7cd9e2ba071e35a30d20420))
* **ui:** make the recorder waveform actually react to audio ([f731a3a](https://github.com/ariso-ai/oats/commit/f731a3aa49d41a58da4383ec03c84a3cb207c6ab))
* **windows:** enforce a single recorder pill ([a77cca7](https://github.com/ariso-ai/oats/commit/a77cca71ca2c4c08a48de859e25d655090e387c0))
* **windows:** guarantee a single recorder pill ([91ad7e6](https://github.com/ariso-ai/oats/commit/91ad7e62da3c59d32638a9eb7bdacd195a6fe049))
* **windows:** guard recorder pill dev assets ([0eb460f](https://github.com/ariso-ai/oats/commit/0eb460f7bc7477bb9d1b127f1beabd18149f8d7e))
* **windows:** recover recording startup ([c30ef17](https://github.com/ariso-ai/oats/commit/c30ef17c10b38ea9da835615b164d4ddf209debe))
* **windows:** recover recording startup ([08aaf9b](https://github.com/ariso-ai/oats/commit/08aaf9bcd2422e03414286a7d5efce4d6975f42e))
* **windows:** reliably raise meetings from tray ([e0b6fba](https://github.com/ariso-ai/oats/commit/e0b6fbad1137dde44fa335a1e4fbcd852b4ff54e))
* **windows:** serialize meetings window presentation ([d98e7ef](https://github.com/ariso-ai/oats/commit/d98e7efe191ad3faadbab637108164dd1e3d0b46))

## [0.19.0](https://github.com/ariso-ai/oats/compare/v0.18.2...v0.19.0) (2026-08-02)


### Features

* **ci:** Authenticode-sign Windows releases by default ([3c7089d](https://github.com/ariso-ai/oats/commit/3c7089d072bdeb286f1aa3ba0a4bfae0a82cf2d1))
* opt-in upload diagnostic data to Sentry.io when using ariso.ai backend ([1861e24](https://github.com/ariso-ai/oats/commit/1861e24a15731d36f263c5e676c0ab52b15dbd33))
* tag diagnostics with the host OS and ship the prod DSN ([bf409a1](https://github.com/ariso-ai/oats/commit/bf409a11eb0a25fa280e91f579d32880b6a5623d))


### Bug Fixes

* address CodeRabbit findings on the upload diagnostics path ([bc457ee](https://github.com/ariso-ai/oats/commit/bc457eecdc503db9548192b705decfa16ae411cc))
* **ci:** address CodeRabbit findings on the Windows release split ([87f805d](https://github.com/ariso-ai/oats/commit/87f805dae4836f5ed74b7fa7ee0df78f931aa334))

## [0.18.2](https://github.com/ariso-ai/oats/compare/v0.18.1...v0.18.2) (2026-07-30)


### Bug Fixes

* **windows:** bundle Visual C++ runtime app-local ([c9ae955](https://github.com/ariso-ai/oats/commit/c9ae955e5445aab2e4b1f64e71f1f8d6f8692751))
* **windows:** bundle Visual C++ runtime app-local ([67f1258](https://github.com/ariso-ai/oats/commit/67f12583f931a186af0fe813a5139ff74c703e09))
* **windows:** normalize Visual C++ file versions ([237b614](https://github.com/ariso-ai/oats/commit/237b614b20b104e8e9b0c2116e118a0a49b7b672))

## [0.18.1](https://github.com/ariso-ai/oats/compare/v0.18.0...v0.18.1) (2026-07-30)


### Bug Fixes

* make ari will join chip conditional ([6811343](https://github.com/ariso-ai/oats/commit/6811343bf8d4d31a0c229d99ef7122c89bbfd6be))
* make ari will join chip conditional ([a19eb01](https://github.com/ariso-ai/oats/commit/a19eb01084f2b68bfc4f1fe1d0e54176baf0519b))
* **windows:** address remaining review findings ([bf3322e](https://github.com/ariso-ai/oats/commit/bf3322efc33ba569b01e4220fa9f7c819b0fe1a4))
* **windows:** bundle recent installer and desktop reliability fixes ([cdb0dc6](https://github.com/ariso-ai/oats/commit/cdb0dc660691f09bc0dc7c02c8e5f3a84f8bf4c8))
* **windows:** harden NSIS migration and uninstall cleanup ([6634890](https://github.com/ariso-ai/oats/commit/6634890d2a09fd4e172a83c558b3a58d9f839140))
* **windows:** hide native menu in settings ([4d7c76b](https://github.com/ariso-ai/oats/commit/4d7c76b374f6a193b48020500b85d21a00289648))
* **windows:** make NSIS template patch EOL-independent ([1c88d12](https://github.com/ariso-ai/oats/commit/1c88d12d6125a850429cba92add9422a898849e7))
* **windows:** make recorder drag deterministic ([46715cb](https://github.com/ariso-ai/oats/commit/46715cb8f2d450bc613e2d923c57f29e160789e6))
* **windows:** make recorder pill draggable ([2c17353](https://github.com/ariso-ai/oats/commit/2c1735363d12fa3a5b085227652908e389511fa2))
* **windows:** preserve settings close behavior ([57933dc](https://github.com/ariso-ai/oats/commit/57933dc4efc468eed0d4e5869c1d8d82daa2b1ca))
* **windows:** ship high-resolution shortcut icon ([903b687](https://github.com/ariso-ai/oats/commit/903b68705d43c502755a14d174fff76af9bfcfa5))

## [0.18.0](https://github.com/ariso-ai/oats/compare/v0.17.1...v0.18.0) (2026-07-28)


### Features

* add Locate button to pending upload rows ([0806d4a](https://github.com/ariso-ai/oats/commit/0806d4ae2d4e92397ab9de3ae82876043f53ef53))
* add Locate button to pending upload rows ([32522ee](https://github.com/ariso-ai/oats/commit/32522eec4aa8426e7c5fc40245f945fbef2907e6))
* add meeting-switch watch module ([4b0c860](https://github.com/ariso-ai/oats/commit/4b0c86068234adbb1169c2e06051bc98f234a5e9))
* add signed Windows auto-updates ([e66b181](https://github.com/ariso-ai/oats/commit/e66b181241e46cc2f24011d3a8b1f54c92a74986))
* add signed Windows auto-updates ([3b1a9c9](https://github.com/ariso-ai/oats/commit/3b1a9c99057442eeba6595441d6d53cf139a5628))
* add switch mode to the meeting-started prompt card ([50feffe](https://github.com/ariso-ai/oats/commit/50feffe4546b138db3681377565758f45589f1f8))
* improves the meeting prep user prompt ([3639c05](https://github.com/ariso-ai/oats/commit/3639c05e2e52a9e2dcc87018a92eddab99f978c4))
* meeting prep in the desktop meeting detail view ([85f4045](https://github.com/ariso-ai/oats/commit/85f4045e0458e1983e83bcc72e72c365dbb9e6da))
* rename meeting-end prompt window plumbing to meeting-switch ([f6a6906](https://github.com/ariso-ai/oats/commit/f6a69062832a1a87a87ebf920a046d64cec847f5))
* trigger meeting prep from inbox-message-ready and open it in-app ([d3521d5](https://github.com/ariso-ai/oats/commit/d3521d5d2954b0a5a3cd0bc595c8b7188f63e93b))


### Bug Fixes

* add missing title_is_default to a transcribe test fixture ([364fbb9](https://github.com/ariso-ai/oats/commit/364fbb9d5455760ca8b7eea7c1e160f651f2f1bf))
* address Windows release review findings ([7607a4c](https://github.com/ariso-ai/oats/commit/7607a4cc96de5e171e9b6b1a4a58704d75bb9283))
* Authenticode-sign generated NSIS uninstaller ([5689a15](https://github.com/ariso-ai/oats/commit/5689a155c3fbbb0428616210793658f43966f53e))
* build frontend before Windows cache target ([793600c](https://github.com/ariso-ai/oats/commit/793600c5ba809285804410128dd5866f156e2df4))
* do not show canclled meeting on menu bar ([af1a42e](https://github.com/ariso-ai/oats/commit/af1a42e7c0be18e7bf489fefdb1d624ac38b3325))
* harden Windows signer diagnostics ([0cd7a31](https://github.com/ariso-ai/oats/commit/0cd7a31b43ed5d9fbeeb050ab877fd0d3d7362ae))
* hide future meetings from the Meetings history list ([1e841f2](https://github.com/ariso-ai/oats/commit/1e841f28548c8f398940af221c764ef772bbd14a))
* hide future meetings from the Meetings history list ([e8c6c9e](https://github.com/ariso-ai/oats/commit/e8c6c9ec2516aa3c2fd75ea2b54693d89c6d0162)), closes [#263](https://github.com/ariso-ai/oats/issues/263)
* indicator for cancelled meeting ([33adcce](https://github.com/ariso-ai/oats/commit/33adcce60ebc8c2bf4509fe731da7dbbb3d6ef4e))
* keep signer cleanup from masking results ([6363aef](https://github.com/ariso-ai/oats/commit/6363aef52c9a5a421f5c1ce3099b253ab23dc825))
* mark canceled meetings and keep them out of the menu bar ([98fac50](https://github.com/ariso-ai/oats/commit/98fac50dfd67487a748a119256c03d321ac475f1))
* run Tauri signer with PowerShell 7 ([e827419](https://github.com/ariso-ai/oats/commit/e82741993801820d1d76931182830ce0e6886be3))
* surface safe eSigner diagnostics ([6d0cd42](https://github.com/ariso-ai/oats/commit/6d0cd4229c4bb835bdb41bce6c5b9ea982f33319))

## [0.17.1](https://github.com/ariso-ai/oats/compare/v0.17.0...v0.17.1) (2026-07-21)


### Bug Fixes

* clear the 'Upload failed' pill after a pending upload succeeds ([42aca65](https://github.com/ariso-ai/oats/commit/42aca65367a070fbd248983118101f1d619f2bee))
* do not show failed pill after successful upload ([3288608](https://github.com/ariso-ai/oats/commit/328860866d21a58d162cb14546028756434da7d7))
* preserve meeting id when resuming pending uploads ([2a97c2e](https://github.com/ariso-ai/oats/commit/2a97c2e9504d3d5cec30a8a67f843802e813927f))
* preserve meeting id when resuming pending uploads ([1949ba3](https://github.com/ariso-ai/oats/commit/1949ba3219268e572991a781ba6b075a118f8d1d))
* unblock macOS releases from Windows signing ([1fa3453](https://github.com/ariso-ai/oats/commit/1fa3453ee4bd063e149ce0e6fd2fbba571d54f7b))
* unblock macOS releases from Windows signing ([2e234a7](https://github.com/ariso-ai/oats/commit/2e234a794747fedd99333b3ebc911065a7fb58ca))

## [0.17.0](https://github.com/ariso-ai/oats/compare/v0.16.0...v0.17.0) (2026-07-19)


### Features

* add play button for buffered recordings in Pending Uploads ([1799613](https://github.com/ariso-ai/oats/commit/17996137c1217338d2b3f540ddd43d64747a91f3)), closes [#229](https://github.com/ariso-ai/oats/issues/229)
* harden Windows local parity and releases ([e9de46b](https://github.com/ariso-ai/oats/commit/e9de46b400c266b4f460bb569c0bd87fe7846e01))
* play button for buffered recordings in Pending Uploads ([229b490](https://github.com/ariso-ai/oats/commit/229b490d256bd3e4b2737e5e8cca75684e5f8ff2))
* run the OAuth handshake in the default browser via a loopback c… ([f816224](https://github.com/ariso-ai/oats/commit/f816224aeeb8d12829d99f340edd9f74f07c5326))
* run the OAuth handshake in the default browser via a loopback callback ([ea3cd55](https://github.com/ariso-ai/oats/commit/ea3cd5587c9476a16dceccfecedfd530d7781f3a))
* treat the next meeting's start as the stop-prompt transition point ([4ab1d41](https://github.com/ariso-ai/oats/commit/4ab1d41a15d7132935a1b072ec0a4ab85d0bb9fd)), closes [#230](https://github.com/ariso-ai/oats/issues/230)
* **windows:** add native audio parity ([2835acd](https://github.com/ariso-ai/oats/commit/2835acdb65cf2ee378784d09df39e15c495e757a))


### Bug Fixes

* adds required permission ([a6a4667](https://github.com/ariso-ai/oats/commit/a6a466705b74b0143638b8fb11aa0e761bc7ea03))
* **ci:** scope MLX resource to macOS ([17798ca](https://github.com/ariso-ai/oats/commit/17798cac10f33d6df41dad72a71c683a807717eb))
* harden Windows local production paths ([1e564d0](https://github.com/ariso-ai/oats/commit/1e564d09465674cae5de501d3de8a2cc5792e637))
* match settings titlebar background ([071d900](https://github.com/ariso-ai/oats/commit/071d900acc756683ae62555a5b939eed969d70c7))
* prompt to stop recording when the next calendar meeting starts ([6ba6fa6](https://github.com/ariso-ai/oats/commit/6ba6fa6ee5accbd38d1a36efcbd3ad9d54b8cd05))
* **recording:** preserve recorder lifecycle and titles ([5554367](https://github.com/ariso-ai/oats/commit/55543679521989f4bf4c144d03f00ae39f9a1242))
* **recording:** unify Windows launch and refresh flows ([fd307f5](https://github.com/ariso-ai/oats/commit/fd307f5bbc5f5021a7394cb15022723acd01b81d))
* repair autofix regressions in play-button a11y change ([3aa332c](https://github.com/ariso-ai/oats/commit/3aa332cae513877d9c1fcb880205c6f2ce527ef9))
* **updater:** publish immutable payloads ([f56b48f](https://github.com/ariso-ai/oats/commit/f56b48f357607d69558e9ea90c98ac9edc74bbb6))
* **windows:** harden audio capture lifecycle ([2ad04c5](https://github.com/ariso-ai/oats/commit/2ad04c52b4edca113d2d9d8a1872e19bf19b7cf0))
* **windows:** hide local inference consoles ([73395ce](https://github.com/ariso-ai/oats/commit/73395cec3dd08c601dd77d0edf3cac2e07a79677))

## [0.16.0](https://github.com/ariso-ai/oats/compare/v0.15.0...v0.16.0) (2026-07-08)


### Features

* **local:** force-new recording seam in finalize/start-window ([#174](https://github.com/ariso-ai/oats/issues/174)-followup) ([e4c91fc](https://github.com/ariso-ai/oats/commit/e4c91fc74727f45207752bc925d7185144fe189e))
* **local:** regenerate default note title from AI notes ([#208](https://github.com/ariso-ai/oats/issues/208)) ([fe35395](https://github.com/ariso-ai/oats/commit/fe35395662175c9eb0df670984e29002f1219101))
* **recording:** empty detail starts fresh; wire forceNew seam (both backends) ([1c0be7b](https://github.com/ariso-ai/oats/commit/1c0be7b0a181d8efebeb30054d73f63842047009))


### Bug Fixes

* **recording:** empty detail pane starts a fresh recording (both backends) ([cda7cfb](https://github.com/ariso-ai/oats/commit/cda7cfb6c595f7304e79484317bd2ca871388aed))
* **recording:** open_meeting_picker takes only defaultMeetingId ([b12444f](https://github.com/ariso-ai/oats/commit/b12444fd82845d07630834dd76c6ab96a92d7c5b))
* **search:** time-box cmd-K search so it can't hang ([380a4c8](https://github.com/ariso-ai/oats/commit/380a4c860e616ab523609ac61e374a2355be3caf))
* share agent instructions through symlinks ([63ddbee](https://github.com/ariso-ai/oats/commit/63ddbee4ad96e64cb0b26abb7d9ee20b2130569e))

## [0.15.0](https://github.com/ariso-ai/oats/compare/v0.14.0...v0.15.0) (2026-07-07)


### Features

* configurable Obsidian vault directory for local backend ([#200](https://github.com/ariso-ai/oats/issues/200)) ([30a7103](https://github.com/ariso-ai/oats/commit/30a71032abea5c5a5301e0f1a685bbe1dc9d514c))
* continue an existing meeting when Start recording is clicked with a meeting open ([eea4353](https://github.com/ariso-ai/oats/commit/eea435348f6319aa80a584685556af8016e9abaa))
* **library:** decideStartRecording helper for new-vs-continue branching ([8c3848f](https://github.com/ariso-ai/oats/commit/8c3848f59604e68d61ea4b1ea5ed16a8d678bb5f))
* **library:** New-vs-Continue choice dialog + promise driver ([2efe069](https://github.com/ariso-ai/oats/commit/2efe0693b0fd71d0dc2daca0989d9740b0aef8e5))
* **library:** prompt New-vs-Continue when a meeting is open on Start ([eccacd0](https://github.com/ariso-ai/oats/commit/eccacd08710926e6f80e35931ed88023e84d4b9d))
* local-backend Obsidian vault for notes + audio ([e0d231d](https://github.com/ariso-ai/oats/commit/e0d231d2dcfc4f51ee0ead6a7dc3370511714933))
* **local:** force-append seam in finalize_core for continue-recording ([133ca41](https://github.com/ariso-ai/oats/commit/133ca41333fc465a4f1075a3db016079c685b74b))
* **local:** thread localAppendId from waveform window into finalize ([c6a137c](https://github.com/ariso-ai/oats/commit/c6a137ca5df9649d2a03ba82145367b9437e1909))
* **picker:** feature the open meeting as the default choice ([64dc333](https://github.com/ariso-ai/oats/commit/64dc33363fa61c9052bf3f615f9e4d964809b50c))
* **recorder:** thread localAppendId into the waveform window URL ([41fec5a](https://github.com/ariso-ai/oats/commit/41fec5a408501e5935604e3b5506d6809b76e0bd))
* **settings:** front-truncate vault path under 20 chars ([a1b12c7](https://github.com/ariso-ai/oats/commit/a1b12c7cd4751c9e80566f8ccb19e454cd79bcd5))
* **settings:** refine vault-location UX ([00ee9f8](https://github.com/ariso-ai/oats/commit/00ee9f8fe831815d6c3dda32aeae07ff25c203e5))
* **vault:** add audio_file and notes_written to RecordingMeta ([d36f71d](https://github.com/ariso-ai/oats/commit/d36f71d2bdff9e51bba4a113782435b6fc871329))
* **vault:** add dialog plugin + vault dir tauri wrappers ([9f8c0d0](https://github.com/ariso-ai/oats/commit/9f8c0d0cfd2b1060f9e2c4d33fff6d406626b29b))
* **vault:** audio attachment read/write ([00ae951](https://github.com/ariso-ai/oats/commit/00ae951bd7c69c82910a372963d91cca18432770))
* **vault:** configurable vault root override + .oats meta dir ([8ca2249](https://github.com/ariso-ai/oats/commit/8ca2249b6900e0fcec88b5c929f1ed539eb4bc3c))
* **vault:** create the vault at startup ([acf56d9](https://github.com/ariso-ai/oats/commit/acf56d9d1444e99153afaad0eb24f1cc6b41a919))
* **vault:** get_vault_dir / set_vault_dir commands ([b65aa61](https://github.com/ariso-ai/oats/commit/b65aa61b16831dbe8ffd091b724a04cd4ff10f2b))
* **vault:** has_note/has_audio reflect vault artifacts ([a029dc6](https://github.com/ariso-ai/oats/commit/a029dc6a47955c9e3d3f9ae59e093ef13a76cfff))
* **vault:** note vault location and sync privacy in Settings ([8142f11](https://github.com/ariso-ai/oats/commit/8142f11916624cc00a65b9289706fed6718bc6ff))
* **vault:** note_basename and collision-safe unique_basename ([25c8bdc](https://github.com/ariso-ai/oats/commit/25c8bdc113a7a47cc9891cd7ca8146e108de695c))
* **vault:** notes regeneration replaces the vault note ([200ebc8](https://github.com/ariso-ai/oats/commit/200ebc8fdc3943bb4805b34cbeae7cbde5d16755))
* **vault:** one-time legacy-recordings migration + startup override wiring ([47ec4a0](https://github.com/ariso-ai/oats/commit/47ec4a03b063ba3572d2b0ab0cc00f0ca43791b2))
* **vault:** play audio from the vault with legacy fallback ([8844f7a](https://github.com/ariso-ai/oats/commit/8844f7a96c5da44899c8763e30749185f0781b76))
* **vault:** read/open notes from the vault with legacy fallback ([0730d95](https://github.com/ariso-ai/oats/commit/0730d95117abb03bead7c50c178fa9b1a371384c))
* **vault:** render_note and note_body ([154a426](https://github.com/ariso-ai/oats/commit/154a4265a66616a8673ace345318027c1c9c40fa))
* **vault:** resolve local recordings under the vault's .oats dir ([cb6f15f](https://github.com/ariso-ai/oats/commit/cb6f15f9b914ebdec7fc9c5d2f79276165ab5582))
* **vault:** scan_vault, find_note, read_note by oats_id ([8f95341](https://github.com/ariso-ai/oats/commit/8f953419e3a3d5b06f3751be4714c03124e74a05))
* **vault:** Settings vault-location control + Library refresh on change ([568b9b9](https://github.com/ariso-ai/oats/commit/568b9b914b7abe52b1309985afc92ed9eb5aeb19))
* **vault:** store local recording audio only in the vault ([6c5fc5c](https://github.com/ariso-ai/oats/commit/6c5fc5cf02812b6ca0daf168d8c09fd71ae4f028))
* **vault:** vault root and ensure_vault bootstrap ([952252f](https://github.com/ariso-ai/oats/commit/952252f7dbebced8ef05d41295161d157b1a2222))
* **vault:** write generated notes into the vault ([c2cee38](https://github.com/ariso-ai/oats/commit/c2cee382fd3cf28f2fbc277c89a41502e67741c7))
* **vault:** write_note and delete_recording_artifacts cascade ([7d2392b](https://github.com/ariso-ai/oats/commit/7d2392b82ae3fb01ecbcc7cd4d298b7da26ebb65))


### Bug Fixes

* **ci:** stop CodeQL Swift from starving the runner + skip no-Swift runs ([f5754fd](https://github.com/ariso-ai/oats/commit/f5754fd9281f7d38425e86ace51c5c19f8dfc313))
* **ci:** stop CodeQL Swift from starving the runner + skip no-Swift runs ([af000e7](https://github.com/ariso-ai/oats/commit/af000e771ab377484e517262c32aa4a7f6d4528e))
* close open meeting when switching backend ([f8b1e3b](https://github.com/ariso-ai/oats/commit/f8b1e3bd216bcc370457a7c0a7cdbba4ce700a51))
* **deps:** adapt to tungstenite 0.29 Utf8Bytes Message API ([a246787](https://github.com/ariso-ai/oats/commit/a246787a0d3f2f4df0ca940d87a9a0b53a2b6f7b))
* **library:** correct attendees popover a11y semantics ([27bbde8](https://github.com/ariso-ai/oats/commit/27bbde8ff5f50ae82a6b223526fa0d6eb1c2f7f1))
* **library:** relabel choice dialog buttons + pointer cursor on hover ([a5eb1e7](https://github.com/ariso-ai/oats/commit/a5eb1e7833141baf793b218c6c2a6b90bfdc10ab))
* **library:** show attendees dropdown in meeting detail ([99a9715](https://github.com/ariso-ai/oats/commit/99a9715426388ace870cfb13e8999af005111997))
* **library:** show attendees dropdown in meeting detail ([f62aa2d](https://github.com/ariso-ai/oats/commit/f62aa2dca9f2e8fdfe8641fc7633eb66bc9630d0)), closes [#143](https://github.com/ariso-ai/oats/issues/143)
* **local:** validate forced append-target id before path join ([e282aa8](https://github.com/ariso-ai/oats/commit/e282aa8d712717e490dacea8f0750bd8aa0baa28))
* **menu:** open Settings window from the app menu ([daeea65](https://github.com/ariso-ai/oats/commit/daeea6586ef151983c3fee2134d7d89ea3f1073f))
* **menu:** open Settings window from the app menu ([e4fb6a7](https://github.com/ariso-ai/oats/commit/e4fb6a76d52bfc6a7ed7afbbfad034216bf6b33d)), closes [#212](https://github.com/ariso-ai/oats/issues/212)
* **notes:** migrate to @tiptap/markdown and fix list/checkbox rendering ([4104f95](https://github.com/ariso-ai/oats/commit/4104f9592f22d36c463ce65dd80f248b776e2fef))
* **notes:** migrate to @tiptap/markdown and fix list/checkbox rendering ([ddc5cad](https://github.com/ariso-ai/oats/commit/ddc5cad2b9363c7ece0d7dd48f64627424d20705))
* **picker:** shared View-all list + real forced-default fallback; reject id 0 ([a0dd738](https://github.com/ariso-ai/oats/commit/a0dd738fe84ff9dbc7287f46de01b2c37d24f54f))
* propagate in-app rename to the vault note + attachment ([bc33230](https://github.com/ariso-ai/oats/commit/bc332306d21393e99546ddd578fc872fc830c88b))
* reset meeting in detail section when switching backend ([e13827f](https://github.com/ariso-ai/oats/commit/e13827f66392566d76dc79f6db330a5a8ecf4b22))
* **vault:** gate test-only clear_vault_override behind #[cfg(test)] ([aacfaf0](https://github.com/ariso-ai/oats/commit/aacfaf06c7f6b826518a283ced6d478e7d87e387))
* **vault:** has_audio reflects vault attachment existence ([dc35fe4](https://github.com/ariso-ai/oats/commit/dc35fe47307be634971d91e91a5cb45df8bbd453))
* **vault:** keep failed clips durable when vault creation fails ([e45e5fc](https://github.com/ariso-ai/oats/commit/e45e5fcb4ce67a95616ed95844b4d5b2c8417cce))
* **vault:** propagate in-app rename to the vault note and attachment ([4425246](https://github.com/ariso-ai/oats/commit/4425246e2c502c0b1522cc7bc6c1ff47e63e1d07))
* **vault:** restore note in place when attachment rename fails ([552433b](https://github.com/ariso-ai/oats/commit/552433bdbaf1814de580f16061d3eb0d3a8a2196))
* **vault:** scope dialog capability to settings window; path overflow + test-mock hygiene ([1251a2e](https://github.com/ariso-ai/oats/commit/1251a2e8e007b4ee62f889eb3dace0cbd1a6addc))

## [0.14.0](https://github.com/ariso-ai/oats/compare/v0.13.0...v0.14.0) (2026-07-03)


### Features

* local (offline) multi-recording — append resumed clips to the recent recording ([1cbf40a](https://github.com/ariso-ai/oats/commit/1cbf40abf46f22704e281aed4daf29169bf638ed))
* **local:** 5-min append-window decision ([d8f1402](https://github.com/ariso-ai/oats/commit/d8f1402c81c23b007b5c16efa9a141f38b642a46))
* **local:** append a resumed clip to the recent recording ([0bfc83d](https://github.com/ariso-ai/oats/commit/0bfc83db30262e733e74f44cb0e5bb862527b6b4))
* **local:** persist structured segments.json per recording ([cf3ea77](https://github.com/ariso-ai/oats/commit/cf3ea77a5f7c9f6ef0098dcb684bad477e1c937a))
* **local:** pure offset helpers for stitching clips ([8a276af](https://github.com/ariso-ai/oats/commit/8a276afa21761a5607ab1c9e3a650a8464b6c84c))


### Bug Fixes

* **local:** crash-safe append ordering + explicit failed-clip save + clear notes_error ([3f60ddc](https://github.com/ariso-ai/oats/commit/3f60ddcd09119f7a71380c9bfeed86ad6ba5d707))
* **local:** discard superseded notes output on append ([01b15f8](https://github.com/ariso-ai/oats/commit/01b15f88a80e56187ebf9db805c9b1daf87c2e2b))
* **local:** dock resume to the current meeting instead of a phantom new note ([b432bd6](https://github.com/ariso-ai/oats/commit/b432bd6d5dc6e604ffeb46ddffb6df912c09aed8))
* **local:** fall back to fresh recording when target unreadable + doc clarifications ([7e30577](https://github.com/ariso-ai/oats/commit/7e305770dc2a38f1d874674e63ea041566157ace))

## [0.13.0](https://github.com/ariso-ai/oats/compare/v0.12.0...v0.13.0) (2026-07-02)


### Features

* clearer editable-name affordances in MeetingDetailView ([b202710](https://github.com/ariso-ai/oats/commit/b202710a1052385dfaff90edb8c00aec130d3017))
* clearer editable-name affordances in MeetingDetailView ([b76435d](https://github.com/ariso-ai/oats/commit/b76435d5c077b81a45a76f44d5894f4a570f53b7))
* cloud multi-recording support in oats (stacked clips, per-clip transcript + delete) ([1f0b409](https://github.com/ariso-ai/oats/commit/1f0b409a9dba591f8581de9fb4c43694ddad104b))


### Bug Fixes

* activate clip rows on Space + aria-pressed (CodeRabbit) ([525997e](https://github.com/ariso-ai/oats/commit/525997e4835e976a48e228bc8d4e8b781c1c3632))
* **deps:** enable reqwest "query" feature for 0.13 ([a173c93](https://github.com/ariso-ai/oats/commit/a173c93d3a48b257c1a1f5192aa4d304fb839fc7))
* **deps:** unify on rustls + ring TLS under reqwest 0.13 ([5b92285](https://github.com/ariso-ai/oats/commit/5b92285abbe8ad1d310a4784d4e5eae7e014a6fc))
* visible keyboard-focus ring on editable titles (CodeRabbit) ([196e49e](https://github.com/ariso-ai/oats/commit/196e49e66d564824f5df32f42eb0b7e36b2f061d))

## [0.12.0](https://github.com/ariso-ai/oats/compare/v0.11.0...v0.12.0) (2026-06-30)


### Features

* check for updates every 2h while running ([d23f789](https://github.com/ariso-ai/oats/commit/d23f7897408337d0c3ca708e5cd03b6a8b4c6349))
* check for updates every 2h while running ([5133f23](https://github.com/ariso-ai/oats/commit/5133f2313921ea88ea35f60a64b96f6f4744f52c))

## [0.11.0](https://github.com/ariso-ai/oats/compare/v0.10.0...v0.11.0) (2026-06-30)


### Features

* Meeting stop reminder notification setting (on by default) ([3d11e65](https://github.com/ariso-ai/oats/commit/3d11e655c3dd275d463ef68c4639fbd4b9bdc35f))
* Meeting stop reminder notification setting (on by default) ([88e0f7f](https://github.com/ariso-ai/oats/commit/88e0f7fd3ba1f922c6a8eed852f4d53e9fcd76dd))
* meeting-end prompt window + commands ([#157](https://github.com/ariso-ai/oats/issues/157)) ([3560b10](https://github.com/ariso-ai/oats/commit/3560b1049a35f291b0d7cfd37417f57079ae8d5b))
* meeting-end stop prompt for back-to-back calls ([#157](https://github.com/ariso-ai/oats/issues/157)) ([c63ece5](https://github.com/ariso-ai/oats/commit/c63ece570757be0275b1543d612ae137c85c8f20))
* meeting-end stop watch wiring in WaveformView ([#157](https://github.com/ariso-ai/oats/issues/157)) ([f08e9ec](https://github.com/ariso-ai/oats/commit/f08e9ecc0f0f5c2a55a73a7125c6ae7e32c36a34))
* meeting-end watch pure helpers ([#157](https://github.com/ariso-ai/oats/issues/157)) ([4f6774f](https://github.com/ariso-ai/oats/commit/4f6774f8fdcb47d7ad2bf377c02aa6688cc8f2ee))
* MeetingEndPromptView + route ([#157](https://github.com/ariso-ai/oats/issues/157)) ([b7b68e7](https://github.com/ariso-ai/oats/commit/b7b68e754257f465f587fb54dd8705500474440b))
* native microphone capture via Core Audio input (no voice-processing duck) ([aed1d6b](https://github.com/ariso-ai/oats/commit/aed1d6b229258c912472006849d0129f0d7561f9))
* native microphone permission (AVCaptureDevice) ([1bc7ea9](https://github.com/ariso-ai/oats/commit/1bc7ea95c8f2f676f9c26ff8e02d191023e0eb9d))
* native microphone permission + capture wrappers (frontend) ([f646477](https://github.com/ariso-ai/oats/commit/f646477884780f74ad2f25f451b243ad2d60fb4c))
* parseMeetingEndPromptParams ([#157](https://github.com/ariso-ai/oats/issues/157)) ([5b636f0](https://github.com/ariso-ai/oats/commit/5b636f03b42965222613b4d8e2eeee2f78c8c522))
* register microphone capture + permission commands ([d7dade9](https://github.com/ariso-ai/oats/commit/d7dade9ca2a17ff75d0c9be9242bacd07657d008))
* request_mic_monitor_rearm to re-arm after meeting-end stop ([#157](https://github.com/ariso-ai/oats/issues/157)) ([6b217ec](https://github.com/ariso-ai/oats/commit/6b217ec8a97305a7518949eb64c0d39d32e0348a))
* source microphone from native capture instead of getUserMedia (issue [#159](https://github.com/ariso-ai/oats/issues/159)) ([703408e](https://github.com/ariso-ai/oats/commit/703408efd49954304068bb9795e1e19e7fa924b5))


### Bug Fixes

* **#159:** native mic capture to eliminate startup system-audio ducking ([bc944eb](https://github.com/ariso-ai/oats/commit/bc944ebf22373bd3728c6193b85091ef737d3283))
* accept non-interleaved mono mic format (issue [#159](https://github.com/ariso-ai/oats/issues/159)) ([beff37f](https://github.com/ariso-ai/oats/commit/beff37f353cd7496bbb8563d6cee9d328f030f78))
* gate meeting-end lookup on reminder setting, not just the timer ([3256b39](https://github.com/ariso-ai/oats/commit/3256b392e1dee0ef6e6c82000d7cbd656038cb57))

## [0.10.0](https://github.com/ariso-ai/oats/compare/v0.9.0...v0.10.0) (2026-06-21)


### Features

* new setting option for silence detection ([8cc68a1](https://github.com/ariso-ai/oats/commit/8cc68a1cbae3285b59a1d800286bec384314007c))
* replace silence notification with an in-app prompt window ([b92b2b7](https://github.com/ariso-ai/oats/commit/b92b2b7252dab7ccd9f1d278da4492d263b65b23))
* replace silence notification with an in-app prompt window ([2ee2f32](https://github.com/ariso-ai/oats/commit/2ee2f32216f4defb1f189f7ca7ac650cd845f9c6))
* verify on-device STT model downloads from a pinned R2 mirror ([15c755f](https://github.com/ariso-ai/oats/commit/15c755ff0a778092355973b5d531b1ddf88cd4c9))
* verify on-device STT model downloads from a pinned R2 mirror ([c62dc0b](https://github.com/ariso-ai/oats/commit/c62dc0b528978e25a5cc6940e15ae752e8a78626))


### Bug Fixes

* guard null device UID and validate tap format (GHSA-cvf3-62r6-ch7v) ([b80a621](https://github.com/ariso-ai/oats/commit/b80a621e3b00f685de220b6898819317e48c410a))
* guard null device UID and validate tap format in system-audio capture ([b64a966](https://github.com/ariso-ai/oats/commit/b64a966b86df5a3b0aa7efa79b679728e37ee25d))
* publish Homebrew cask checksum via PR, point cask at R2 ([f682c93](https://github.com/ariso-ai/oats/commit/f682c9330ee32fd44b66a6f8d485e0d242b89a34))
* publish Homebrew cask checksum via PR, point cask at R2 ([1e10ef9](https://github.com/ariso-ai/oats/commit/1e10ef9bedf327df7b04d09dbac9fa6d5896c236)), closes [#147](https://github.com/ariso-ai/oats/issues/147)
* verify on-device LLM model downloads with pinned SHA-256 ([c4af2d8](https://github.com/ariso-ai/oats/commit/c4af2d8e36875231c25f1cb6cf56c6f074c75b3a))

## [0.9.0](https://github.com/ariso-ai/oats/compare/v0.8.1...v0.9.0) (2026-06-19)


### Features

* add Ari-join confirm composable and dialog ([64cc999](https://github.com/ariso-ai/oats/commit/64cc999a1b69936f06c3bf4f62f087fa3b73aa3f))
* add arisoTruthy and shouldConfirmAriJoin helpers ([b1bc708](https://github.com/ariso-ai/oats/commit/b1bc708981d15c6c3de8d8f8c144ed9a56ab3c2c))
* confirm Ari auto-join before recording from the library ([098cf09](https://github.com/ariso-ai/oats/commit/098cf09c29e2dcbc7bb0585ccc1fbad953a0d041))
* confirm Ari auto-join before recording from the meeting picker ([4b4e0b1](https://github.com/ariso-ai/oats/commit/4b4e0b1b4901eb81858fb873f6e328a714b89201))
* meeting prompt corner dismiss + Take notes split menu ([4cbcf81](https://github.com/ariso-ai/oats/commit/4cbcf81ad5c4cc443475aa92a8bf403914e81edc))
* meeting-prompt URL-query parser ([25909e8](https://github.com/ariso-ai/oats/commit/25909e8634d789cb3bfa8c56bc31321d9de3a927))
* meeting-start notification view + route ([41b3dd8](https://github.com/ariso-ai/oats/commit/41b3dd8597eb586d373ed752cf3498cd7a03d173))
* meeting-start notification with countdown bar ([#121](https://github.com/ariso-ai/oats/issues/121)) ([61eafcf](https://github.com/ariso-ai/oats/commit/61eafcfce32d85f1b63683d937063c367ea609ad))
* open custom meeting-start notification window in place of the UNC prompt ([0196509](https://github.com/ariso-ai/oats/commit/01965091d2505d5a4d79f51ba850d93880f5b88d))
* plumb auto_join_scheduled flag into frontend meeting types ([7c2a29b](https://github.com/ariso-ai/oats/commit/7c2a29b51addc277c0c2ebd1bf6a8196ad39dd65))
* polish meeting-start notification (icon, dismiss, live title) ([a2138f3](https://github.com/ariso-ai/oats/commit/a2138f31400528fe7b608c1dc1e755d19867938d))
* show 'Ari will join' label on attendee lines ([19a4272](https://github.com/ariso-ai/oats/commit/19a4272dfcf9b7fa46eae78ee70bc9fcde26f009))


### Bug Fixes

* add checksum-backed Homebrew cask install ([abc974a](https://github.com/ariso-ai/oats/commit/abc974ae2ef04db2236789d3565d9c2a5336fd4f))
* align meeting prompt view with the app design system ([0dc7b8d](https://github.com/ariso-ai/oats/commit/0dc7b8d0d377e7830d8614232ea3adcc559bf414))
* align meeting prompt view with the app design system ([968e6fb](https://github.com/ariso-ai/oats/commit/968e6fb8f78a4db66405aa46be49adf7763463d9))
* corner dismiss as a bordered circle straddling the card corner ([366abc3](https://github.com/ariso-ai/oats/commit/366abc3aa8b3dfc751326a51164b7e6d03915869))
* dismiss as a secondary pill button + rectangular corner close ([8140e0f](https://github.com/ariso-ai/oats/commit/8140e0fd745e9ed787f2fe07f3060bdabe2ec8fe))
* enlarge corner dismiss and match Dismiss width to Take notes ([50c6623](https://github.com/ariso-ai/oats/commit/50c6623c9837488b8572d714189265c7a360f90e))
* make appdmg optional for installs ([0ce228c](https://github.com/ariso-ai/oats/commit/0ce228c84bdfe98bb9b0bffbdc3e199600559ceb))
* make enabledPlugins a record to match settings schema ([11a49c9](https://github.com/ariso-ai/oats/commit/11a49c9dffdc8125d0eba2f29868b4ee29c0cab7))
* make enabledPlugins a record to match settings schema ([53f604c](https://github.com/ariso-ai/oats/commit/53f604c459c743b8703f9add214d5e62eb43c839))
* make meeting prompt fill its window and clip the countdown bar ([0c517ac](https://github.com/ariso-ai/oats/commit/0c517ac2b67f52b98a101034aedb23b48899672c))
* notarize composed dmg ([8e3b08e](https://github.com/ariso-ai/oats/commit/8e3b08e24f5645a5d9a5c3b689d641976bb6ce0a))
* **recorder:** derive elapsed time from wall-clock, not timer ticks ([6aadc54](https://github.com/ariso-ai/oats/commit/6aadc54559991f68c948aea6bff6dab7876bc70c))
* shorten meeting prompt window with symmetric vertical padding ([f126a39](https://github.com/ariso-ai/oats/commit/f126a3904b27881cc90329a767b1da25150aa373))
* show Google avatar in Settings account row ([4024c59](https://github.com/ariso-ai/oats/commit/4024c59303c1c29985d1e049ce0001c3d852dc9f))
* tighten meeting prompt dismiss corner and dropdown placement ([007db3e](https://github.com/ariso-ai/oats/commit/007db3e2880aaa3aa8f73147d8e3c39c98a4c1c1))
* UI tweaks — title width, transcript scrollbar, hide local front-matter ([7317f50](https://github.com/ariso-ai/oats/commit/7317f5045a4db144f9653e17b7b496288ce2a5ef))
* widen editable title, slim transcript scrollbar, hide local front-matter ([182452a](https://github.com/ariso-ai/oats/commit/182452a9c864304c660738c1063d063797144890))

## [0.8.1](https://github.com/ariso-ai/oats/compare/v0.8.0...v0.8.1) (2026-06-18)


### Bug Fixes

* hide model banner on unsupported platforms ([ca70fad](https://github.com/ariso-ai/oats/commit/ca70faddc0bb164f60517bdeba08dc2178f2ad69))
* run release-publish.sh with modern bash on hosted runner ([b2b0100](https://github.com/ariso-ai/oats/commit/b2b0100934256dd18c4fb9a1a82379d2e97538f2))
* run release-publish.sh with modern bash on hosted runner ([98e0c63](https://github.com/ariso-ai/oats/commit/98e0c63d191ec418039c1dd214b6b06bc72e81cb)), closes [#114](https://github.com/ariso-ai/oats/issues/114)
* show Play button for local recordings in Transcript tab ([7a96d56](https://github.com/ariso-ai/oats/commit/7a96d56f9e22c77063c33e9451aaa233456322d1))

## [0.8.0](https://github.com/ariso-ai/oats/compare/v0.7.2...v0.8.0) (2026-06-18)


### Features

* friendly default title for local meetings ([af1566d](https://github.com/ariso-ai/oats/commit/af1566d61670b5860b140ecce94438ed9606f8a9))
* friendly default title for local meetings ([d15fced](https://github.com/ariso-ai/oats/commit/d15fcedb1ed2d761b8def8c14be0c4df6100c670))
* **local:** add Regenerate notes button on the AI Notes tab ([7b04cc1](https://github.com/ariso-ai/oats/commit/7b04cc1d270251f014ca3161b8622880c4226646))


### Bug Fixes

* **local:** clear stale ari-note.md on notes regeneration so it's observable ([59fb01f](https://github.com/ariso-ai/oats/commit/59fb01ff6bfa65568eb29528bc65b357518a75e2))
* **tray:** keep Meetings menu item visible while recording ([c128c42](https://github.com/ariso-ai/oats/commit/c128c42ff92d8c3fc79aadce2cae6ab3f3920df6))
* **tray:** keep Meetings menu item visible while recording ([8c1c298](https://github.com/ariso-ai/oats/commit/8c1c29853758493fcd16220302ce744aef81f710))

## [0.7.2](https://github.com/ariso-ai/oats/compare/v0.7.1...v0.7.2) (2026-06-17)


### Bug Fixes

* lazy-load router views to isolate import failures ([f8abec7](https://github.com/ariso-ai/oats/commit/f8abec74bb8647971c7d316502313a89496a2be3))
* lazy-load router views to isolate import failures ([1d50e2d](https://github.com/ariso-ai/oats/commit/1d50e2de30ecd21ed758bd215d384d68279deeb0))

## [0.7.1](https://github.com/ariso-ai/oats/compare/v0.7.0...v0.7.1) (2026-06-17)


### Bug Fixes

* improves app icon ([ab83daf](https://github.com/ariso-ai/oats/commit/ab83daf66fa5361ce6bf88a9a59b53d45b95c25e))
* improves app icon ([45bcd5b](https://github.com/ariso-ai/oats/commit/45bcd5b1b5681c5cebddd7a289c2d0c82afe7a55))

## [0.7.0](https://github.com/ariso-ai/oats/compare/v0.6.0...v0.7.0) (2026-06-16)


### Features

* local-meeting search dialog in titlebar ([d6aa308](https://github.com/ariso-ai/oats/commit/d6aa308eb1128af30a22970e9edcdbe51db4d209))


### Bug Fixes

* avoid auto loading a meeting into detail view ([6bf4b1e](https://github.com/ariso-ai/oats/commit/6bf4b1ebf9af244fced492a15254b1679330726c))
* avoid auto loading a meeting into detail view ([1ed1ad6](https://github.com/ariso-ai/oats/commit/1ed1ad679f2f86594357d2eda72039d25547c020))
* capture mic raw so recording doesn't lower the user's voice on calls ([992ce08](https://github.com/ariso-ai/oats/commit/992ce0807fe454276813bd4cd41816c3abc33101))
* keep the same search UX ([a6bc6df](https://github.com/ariso-ai/oats/commit/a6bc6df7e61ded892034ab0ddec420f4ffd8f453))
* remove sidecar header ([b1e4eab](https://github.com/ariso-ai/oats/commit/b1e4eab6ab2b82ccafdf2fb4ecd4730077eb8cfd))
* remove sidecar header ([423085a](https://github.com/ariso-ai/oats/commit/423085aa6a6c50044e98659718bb5447fcb2e7ea))
* show today's upcoming meetings and the next day in Up Next card ([f3456eb](https://github.com/ariso-ai/oats/commit/f3456eb433929276f67e24d086d4ddcfeb2742e1))
* show today's upcoming meetings and the next day in Up Next card ([3e960bb](https://github.com/ariso-ai/oats/commit/3e960bb6fa2f43735c7d9dc8e3e821f2845ae4ff))

## [0.6.0](https://github.com/ariso-ai/oats/compare/v0.5.0...v0.6.0) (2026-06-16)


### Features

* add AI Assessment tab and relocate transcript audio player ([4139d0d](https://github.com/ariso-ai/oats/commit/4139d0d48b7c093c4c3adb4c9e9432a33f9cab64))
* add decideRecordingAction decision function for start-recording button ([1fb96bb](https://github.com/ariso-ai/oats/commit/1fb96bb436ee4c9711e1ee5e0c779f7440c55a9d))
* add Up Next opening screen for the meetings window ([15a605b](https://github.com/ariso-ai/oats/commit/15a605bbe070c0c5ac9d7910d71bc9fe27744a3c))
* AI Assessment tab + transcript audio player ([349dc33](https://github.com/ariso-ai/oats/commit/349dc33c8dafd9b4a03fbae8ce0ad3a04ea1c77a))
* customize DMG installer layout ([8f14a79](https://github.com/ariso-ai/oats/commit/8f14a79613dde87737e24be9e636e9409ac0943f))
* drive start-recording button from the active nav view ([1a140ce](https://github.com/ariso-ai/oats/commit/1a140ceb835ab106fae79a86406c30919b349788))
* nav-aware start-recording button + direct-create meeting picker ([334a120](https://github.com/ariso-ai/oats/commit/334a120e1c5182a57f92b2f3204df129c9f6ef6a))
* picker creates a meeting directly when none exist today ([558c1e8](https://github.com/ariso-ai/oats/commit/558c1e8b5261331e6085f0879b603438443f8ffa))
* Up Next opening screen for the meetings window ([578545f](https://github.com/ariso-ai/oats/commit/578545ff8dc9f70531e2887a9b9878f6141596aa))


### Bug Fixes

* fix article grammar ([44ef647](https://github.com/ariso-ai/oats/commit/44ef647c665ef1e7804d1c1c7af9f0af1abe5f10))
* group Meetings list purely by date, drop UPCOMING section ([a19e867](https://github.com/ariso-ai/oats/commit/a19e8675f6fe3d6c774f983b683b347ef52573eb))
* make the My Notes title editable ([e845144](https://github.com/ariso-ai/oats/commit/e8451446683efa2e88f41fc727cd51bdee07b19f))
* make the My Notes title editable ([523c65e](https://github.com/ariso-ai/oats/commit/523c65e231cb1103e2f26ec60734c91eaab8b84a))

## [0.5.0](https://github.com/ariso-ai/oats/compare/v0.4.0...v0.5.0) (2026-06-15)


### Features

* add Ariso meeting share HTTP methods ([9553cd9](https://github.com/ariso-ai/oats/commit/9553cd99183cd11015de62ae46f1aa72de78d058))
* add local-share markdown composer ([93662da](https://github.com/ariso-ai/oats/commit/93662dad0a8deee0a57c8e23d82fcd2b1d69609f))
* add native macOS share_text command ([641e879](https://github.com/ariso-ai/oats/commit/641e87939426c32ac496906a29f16e51cdf36317))
* add Resume control to the failed recorder pill ([f4f3d1d](https://github.com/ariso-ai/oats/commit/f4f3d1d17cc16caa6257de437071b3ef95e380d0))
* add ShareMeetingPopover component ([83935ec](https://github.com/ariso-ai/oats/commit/83935eca5679c4625719daf3a9686b8bdcb376c3))
* append resumed audio to the failed recording on stop ([28722d3](https://github.com/ariso-ai/oats/commit/28722d3f49438f47cbd9640e97219df1e643e073))
* Ariso finalize buffers the full pending-upload meta ([5454c6f](https://github.com/ariso-ai/oats/commit/5454c6feddd5cfbe0cfc2c42469eddbdb3adc304))
* buffer-with-meta, list, and combine pending-upload commands ([a419207](https://github.com/ariso-ai/oats/commit/a419207b17e7cbcdd4335615680f685452f23a8f))
* combine_pending_audio concatenates buffered mp3s by key ([fcdc238](https://github.com/ariso-ai/oats/commit/fcdc238003b6d2f17acd54d40344113d83a295d2))
* list_pending_uploads scans/pairs/sorts buffered uploads ([26ff892](https://github.com/ariso-ai/oats/commit/26ff892243368d39cae7c4769767f1a68ce55183))
* meeting sharing in the desktop detail panel ([8a07059](https://github.com/ariso-ai/oats/commit/8a07059daf19608f0826c90d364edb46cc59cc6b))
* **meetings:** record a new meeting from the picker ([78be690](https://github.com/ariso-ai/oats/commit/78be6903aa34655dc72e1d7e00a2c2ee808902b2))
* **meetings:** record a new meeting from the picker ([c951c06](https://github.com/ariso-ai/oats/commit/c951c06ecf24202410db01ec6147e89ed42c1a1a))
* **models:** per-target download guards so STT and LLM run in parallel ([8b7792b](https://github.com/ariso-ai/oats/commit/8b7792b9ad83869766e9e57d4b22f85d3d9dd096))
* pending bridge gains meta, list, and combine ([99fbdd6](https://github.com/ariso-ai/oats/commit/99fbdd6a59076cee45a3748f2bda8e9170ead93d))
* PendingUploads sidebar section with Upload/Discard all ([5adaf29](https://github.com/ariso-ai/oats/commit/5adaf291158ee594d2b1e51579693bd8af11c2cc))
* persist a metadata sidecar for pending uploads ([c307296](https://github.com/ariso-ai/oats/commit/c30729634047a3740de7a13cfdfcedd22a2be861))
* recover from failed Ariso audio uploads + in-app audio playback ([7bdce04](https://github.com/ariso-ai/oats/commit/7bdce0426d7681e6f21f3b69e5c7c0648d6063ab))
* resume recording from the failed pill, preserving the held audio ([5d55089](https://github.com/ariso-ai/oats/commit/5d55089d557deea419e1c709479b6347ae405d8f))
* **settings:** first-time confirm dialog downloads both local models in parallel ([d7115e5](https://github.com/ariso-ai/oats/commit/d7115e5769fbced613b7c384ad21a9cafc1d01ea))
* **settings:** first-time local model download confirm + scroll fixes ([80bfd4b](https://github.com/ariso-ai/oats/commit/80bfd4bb3079f18b12b33b4340079916e1f68f15))
* **settings:** persist localModelsPrompted flag ([7cd45d8](https://github.com/ariso-ai/oats/commit/7cd45d8ea845e27da8444974af3a9074fe22c4d6))
* **settings:** shouldPromptDownload gate for first-time local models prompt ([29efa1a](https://github.com/ariso-ai/oats/commit/29efa1ac92e6789cab780ac248c69ee1c50a6c17))
* surface PendingUploads in the Library sidebar ([5b768a3](https://github.com/ariso-ai/oats/commit/5b768a3640c131134d9e0332b954d17da3f6dd5d))
* surface share-gating fields on meeting detail ([c0af9c1](https://github.com/ariso-ai/oats/commit/c0af9c1bdc08d3a88736723ec8e43f485def794e))
* usePendingUploads combine/upload/discard logic ([315b36e](https://github.com/ariso-ai/oats/commit/315b36ed697336baeb4eff63c467cba267950da6))
* wire Share button to Ariso popover and local native share ([599efb6](https://github.com/ariso-ai/oats/commit/599efb636add3d155df0581b22e1a528a5c11c97))


### Bug Fixes

* abandon timed-out finalize on resume so the next upload isn't dropped ([b29955b](https://github.com/ariso-ai/oats/commit/b29955bca3312303601702f2ebf19af4238ee8ab))
* cancel pending discard confirmation on pointer leave ([ef948cd](https://github.com/ariso-ai/oats/commit/ef948cdb2b19e5b75fde7ee6190d00c5b565ebb1))
* match tray icon size across light and dark themes ([06e419c](https://github.com/ariso-ai/oats/commit/06e419c1d1c6966f48022bdc51377d4f75a7bdc9))
* match tray icon size across light and dark themes ([4c478c8](https://github.com/ariso-ai/oats/commit/4c478c831c4a141d7635f887a4fd1ee0643b774e))
* **recorder:** stop the vertical pill flashing over the meetings window ([b1208dc](https://github.com/ariso-ai/oats/commit/b1208dcf00409044769fb1f4d3ffab22073579b0))
* **recorder:** stop the vertical pill flashing over the meetings window ([5b6b09c](https://github.com/ariso-ai/oats/commit/5b6b09cd616b6db155d6462fd0107ef8abb463d0))
* **recording:** require Ariso sign-in at in-app recording entry points ([8042f4a](https://github.com/ariso-ai/oats/commit/8042f4ae5d996060db6ad737dc8e624b3898c1a6))
* **recording:** require Ariso sign-in at in-app recording entry points ([b57c554](https://github.com/ariso-ai/oats/commit/b57c554e78c8f4e57ace43747358e30d87d5e447))
* **settings:** hide the scrollbar chrome while keeping vertical scroll ([f897699](https://github.com/ariso-ai/oats/commit/f897699bb7dc26e833d63c41ea2e33373573cd59))
* **settings:** make the settings window scroll vertically when content overflows ([45f0d9f](https://github.com/ariso-ai/oats/commit/45f0d9f7797381615110b4d296e5fa7fb5a0ab63))
* **settings:** scope system audio to "System Audio Recording Only" + highlight active backend ([f943b34](https://github.com/ariso-ai/oats/commit/f943b34b7bcb7ac6aa10722c3197e61e922aa88e))
* **settings:** scope system audio to "System Audio Recording Only" + highlight active backend ([46bd84f](https://github.com/ariso-ai/oats/commit/46bd84f23bb2485ec0892828562f9125b45b209f))
* show the recorder window before getUserMedia so capture can start ([93a4be7](https://github.com/ariso-ai/oats/commit/93a4be79578fc29816b02621b51f4bd38a15f483))
* stop the recording red dot from lingering after a failed upload ([bbf7791](https://github.com/ariso-ai/oats/commit/bbf779137f708c62b3515685f6bd7720c848d1bc))

## [0.4.0](https://github.com/ariso-ai/oats/compare/v0.3.4...v0.4.0) (2026-06-13)


### Features

* automate releases with release-please ([f2994ea](https://github.com/ariso-ai/oats/commit/f2994eac617426d94d31c66d68844c9313364353))
* automate releases with release-please ([d316481](https://github.com/ariso-ai/oats/commit/d316481c96322daf98d3ade549de52d8c4e1f1fa))
* rename + new logo ([dddcb83](https://github.com/ariso-ai/oats/commit/dddcb837c05bfe0a973a0de547d3a1909fad2c06))
* rename the product from Ariso to oats ([555b4fd](https://github.com/ariso-ai/oats/commit/555b4fd5e6d0adafba4ae57451b13ec642abdcdc))
* rename the product from Ariso to oats ([b85aaf4](https://github.com/ariso-ai/oats/commit/b85aaf491a830ed235a12b4b689d2d6bf4c6a09d))
