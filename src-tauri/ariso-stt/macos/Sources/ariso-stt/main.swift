import AVFoundation
import Foundation
import FluidAudio
import MLXLLM
import MLXLMCommon
import MLXHuggingFace
import HuggingFace
import Tokenizers
import TinyASRTranscription

// MARK: - Output contract (must match the Rust `TranscriptResult` deserializer)

struct OutParticipant: Codable {
    let id: Int
    let label: String
}

struct OutSegment: Codable {
    let speaker: Int
    let text: String
    let start: Double
    let end: Double
}

struct OutResult: Codable {
    let language: String
    let durationSeconds: Double
    let participants: [OutParticipant]
    let segments: [OutSegment]
}

/// The TinyASR output: exactly `transcript.schema.json` (string speaker keys,
/// no participants; the host numbers and labels speakers).
struct SchemaSegment: Codable {
    let speaker: String
    let text: String
    let start: Double
    let end: Double
}

struct SchemaResult: Codable {
    let language: String
    let durationSeconds: Double
    let segments: [SchemaSegment]

    init(_ result: OutResult) {
        language = result.language
        durationSeconds = result.durationSeconds
        segments = result.segments.map {
            SchemaSegment(speaker: String($0.speaker), text: $0.text, start: $0.start, end: $0.end)
        }
    }
}

/// A clear, user-facing sidecar failure (printed after "transcribe error: ").
struct SidecarError: Error, CustomStringConvertible {
    let description: String
}

// MARK: - IO helpers (ONLY contract JSON on stdout; logs on stderr)

func argValue(_ name: String) -> String? {
    let a = CommandLine.arguments
    guard let i = a.firstIndex(of: name), i + 1 < a.count else { return nil }
    return a[i + 1]
}

func stderrLine(_ msg: String) {
    FileHandle.standardError.write(Data((msg + "\n").utf8))
}

func fail(_ msg: String) -> Never {
    stderrLine(msg)
    exit(1)
}

/// Run an async body to completion, then exit. `fail()` handles error exits.
///
/// Uses `dispatchMain()` rather than blocking the main thread on a semaphore:
/// swift-huggingface drives model-download progress through a `@MainActor`
/// handler, so a parked main thread would starve the MainActor and the download
/// would deadlock (TCP connected, zero bytes, forever). `dispatchMain()` parks
/// the main thread while still servicing the main queue; the async `Task` exits
/// the process when `body` completes.
func runToCompletion(_ body: @escaping @Sendable () async -> Void) -> Never {
    Task {
        await body()
        exit(0)
    }
    dispatchMain()
}

// MARK: - Timed words -> speaker segments

/// One timed unit of recognized text: a Parakeet token or an aligned Qwen3 word.
struct TimedWord {
    let text: String
    let start: Double
    let end: Double
}

/// Parakeet/SentencePiece tokens use U+2581 ("▁") to mark a leading space.
func renderParakeet(_ words: [TimedWord]) -> String {
    words.map { $0.text }.joined()
        .replacingOccurrences(of: "\u{2581}", with: " ")
        .trimmingCharacters(in: .whitespacesAndNewlines)
}

/// Merge timed words with diarization turns into speaker-attributed,
/// time-ordered segments. Speaker ids are remapped to contiguous 0-based
/// indices in order of first appearance; labels are "Speaker N".
///
/// A word belongs to every turn containing its midpoint. With
/// `assignGapWordsToNearestTurn` false (Parakeet), a word whose midpoint is in
/// no turn is dropped. With it true (Qwen3, whose aligner yields one timed unit
/// per Chinese character, so many sit at turn edges), such a word joins the
/// turn nearest its midpoint (ties go to the earlier turn), so no word is lost.
/// Segment start/end always come from the turn itself.
func mergeTimedWords(
    words: [TimedWord], fullText: String, duration: Double, language: String,
    render: ([TimedWord]) -> String, diarization: [TimedSpeakerSegment],
    assignGapWordsToNearestTurn: Bool = false
) -> OutResult {
    var speakerIndex: [String: Int] = [:]
    var order: [String] = []
    func indexFor(_ speakerId: String) -> Int {
        if let i = speakerIndex[speakerId] { return i }
        let i = order.count
        speakerIndex[speakerId] = i
        order.append(speakerId)
        return i
    }

    var segments: [OutSegment] = []

    if diarization.isEmpty || words.isEmpty {
        // No diarization (or no word timings): a single segment for the whole transcript.
        segments.append(
            OutSegment(speaker: 0, text: fullText, start: 0, end: duration))
    } else {
        let ordered = diarization.sorted { $0.startTimeSeconds < $1.startTimeSeconds }
        func contains(_ turn: TimedSpeakerSegment, _ mid: Double) -> Bool {
            mid >= Double(turn.startTimeSeconds) && mid < Double(turn.endTimeSeconds)
        }
        // Word index -> nearest turn index, for words whose midpoint is in no turn.
        var gapTurn: [Int: Int] = [:]
        if assignGapWordsToNearestTurn {
            for (w, word) in words.enumerated() {
                let mid = (word.start + word.end) / 2.0
                if ordered.contains(where: { contains($0, mid) }) { continue }
                var best = 0
                var bestDistance = Double.infinity
                for (t, turn) in ordered.enumerated() {
                    let start = Double(turn.startTimeSeconds)
                    let end = Double(turn.endTimeSeconds)
                    let distance = mid < start ? start - mid : mid - end
                    if distance < bestDistance {
                        best = t
                        bestDistance = distance
                    }
                }
                gapTurn[w] = best
            }
        }
        for (t, turn) in ordered.enumerated() {
            let start = Double(turn.startTimeSeconds)
            let end = Double(turn.endTimeSeconds)
            // Filtering `words` in order keeps each turn's text in time order.
            let inTurn = words.indices.filter { w in
                let mid = (words[w].start + words[w].end) / 2.0
                return (mid >= start && mid < end) || gapTurn[w] == t
            }.map { words[$0] }
            if inTurn.isEmpty { continue }
            segments.append(
                OutSegment(
                    speaker: indexFor(turn.speakerId),
                    text: render(inTurn),
                    start: start,
                    end: end))
        }
        // If nothing matched (e.g. timing/turn misalignment), fall back to one segment.
        if segments.isEmpty {
            segments.append(
                OutSegment(
                    speaker: indexFor(ordered[0].speakerId),
                    text: fullText,
                    start: 0,
                    end: duration))
        }
    }

    let participants: [OutParticipant] =
        order.isEmpty
        ? [OutParticipant(id: 0, label: "Speaker 1")]
        : order.indices.map { OutParticipant(id: $0, label: "Speaker \($0 + 1)") }

    return OutResult(
        language: language,
        durationSeconds: duration,
        participants: participants,
        segments: segments)
}

/// TinyASR words carry their own punctuation and no leading space.
func renderTinyASR(_ words: [TimedWord]) -> String {
    words.map { $0.text }.joined(separator: " ")
}

/// TinyASR one-shot: detect the language among en/ru/uk over the first five
/// minutes, recognize (silence pad + gap recovery), diarize with models loaded
/// from local files only, and merge into the schema form. Never fetches.
func transcribeTinyASR(audio: URL, modelsURL: URL) throws -> SchemaResult {
    let samples = try AudioConverter().resampleAudioFile(audio)
    let duration = Double(samples.count) / 16000.0

    let engine = try TinyASREngine(
        modelDir: modelsURL.appendingPathComponent(TinyASREngine.modelId))
    let language = engine.detectLanguage(samples.prefix(300 * 16000), fallback: "en")
    let words = try TinyASRRecovery.transcribe(
        samples: samples, language: language, recognizer: engine, meter: engine
    ).map { TimedWord(text: $0.text, start: $0.start, end: $0.end) }

    // Local files only: `downloadIfNeeded` would fetch missing models from
    // Hugging Face, which offline mode must never do.
    let diarizerDir = modelsURL.appendingPathComponent("speaker-diarization")
    let segmentation = diarizerDir.appendingPathComponent("pyannote_segmentation.mlmodelc")
    let embedding = diarizerDir.appendingPathComponent("wespeaker_v2.mlmodelc")
    for model in [segmentation, embedding]
    where !FileManager.default.fileExists(atPath: model.path) {
        throw SidecarError(description: "diarizer model missing: \(model.path)")
    }
    let diarizerModels = try DiarizerModels.load(
        localSegmentationModel: segmentation, localEmbeddingModel: embedding)
    let diarizer = DiarizerManager()
    diarizer.initialize(models: diarizerModels)
    let diarization = try diarizer.performCompleteDiarization(samples, sampleRate: 16000)

    return SchemaResult(
        mergeTimedWords(
            words: words, fullText: renderTinyASR(words), duration: duration,
            language: language, render: renderTinyASR, diarization: diarization.segments,
            assignGapWordsToNearestTurn: true))
}

func mergeSegments(asr: ASRResult, diarization: [TimedSpeakerSegment]) -> OutResult {
    let words = (asr.tokenTimings ?? []).map {
        TimedWord(text: $0.token, start: $0.startTime, end: $0.endTime)
    }
    return mergeTimedWords(
        words: words, fullText: asr.text, duration: asr.duration, language: "en",
        render: renderParakeet, diarization: diarization)
}

// MARK: - Notes (LLM meeting-notes generation)

/// Load the notes LLM from its local directory. The model is downloaded
/// out-of-band by the Rust app from the project CDN (the published weights are
/// HuggingFace Xet-backed, which the Swift HF client can't fetch), so here we
/// only LOAD from disk — no network. Model + tokenizer are read from
/// `<models>/llm/gemma-3-1b-it-qat-4bit/`.
func loadNotesModel(modelsURL: URL) async throws -> ModelContainer {
    let dir = modelsURL
        .appendingPathComponent("llm")
        .appendingPathComponent("gemma-3-1b-it-qat-4bit")
    return try await LLMModelFactory.shared.loadContainer(
        from: dir,
        using: #huggingFaceTokenizerLoader())
}

/// Run the notes model on `transcript` and return the full Markdown notes.
func generateNotes(container: ModelContainer, transcript: String) async throws -> String {
    // System instructions describe the format in prose — with NO copyable
    // placeholder lines — so a small model writes real content instead of
    // echoing the template (which it did when the format was a fill-in scaffold).
    let instructions = """
        You are a meeting-notes assistant. You are given a meeting transcript and you write concise meeting notes in Markdown.

        Rules:
        - Use only facts stated in the transcript. Never invent details, names, or speakers.
        - The transcript labels speakers generically (e.g. "Speaker 1", "Speaker 2"). Do not invent any speaker or person who does not appear in the transcript.
        - Output the notes only — no preamble, no closing remarks, and never repeat or restate these instructions.
        - Output raw Markdown directly. Never wrap the notes in a code fence (do not emit ``` or ```markdown).
        - Use these level-2 (##) sections, in this order: Summary, Key Points, Decisions, Action Items.
        - "Summary" is 2-3 sentences describing what the meeting was about. The other sections are bullet lists.
        - For each action item, state the task. Only attribute it to a speaker if that exact speaker explicitly committed to it in the transcript; otherwise give the task with no owner.
        - Omit any section that has no real content in the transcript (for example, if no decisions were made, leave out the Decisions section entirely). Never write placeholder text under a heading.
        """
    // A repetition penalty is essential here: the small notes model otherwise
    // falls into a degeneration loop, repeating a sentence until maxTokens and
    // emitting the transcript back instead of a summary.
    let session = ChatSession(
        container,
        instructions: instructions,
        generateParameters: GenerateParameters(
            maxTokens: 2048, temperature: 0.3,
            repetitionPenalty: 1.15, repetitionContextSize: 64))
    let raw = try await session.respond(to: "Transcript:\n\(transcript)")
    return stripCodeFence(raw)
}

/// A meeting-notes result: the Markdown notes plus a short generated title.
struct NotesResult: Codable {
    let title: String
    let notes: String
}

/// Generate a short, plain-text title from already-generated notes, reusing the
/// loaded model container. Returns "" if nothing usable comes back.
func generateTitle(container: ModelContainer, notes: String) async throws -> String {
    let instructions = """
        You write a short title for a meeting, given its notes.

        Rules:
        - Output ONLY the title text — no quotes, no Markdown, no preamble, no trailing punctuation.
        - Keep it short and specific: at most 6 words and 40 characters.
        - Use Title Case. Use only facts present in the notes; never invent names.
        - Do not start with "Meeting", "Notes", "Summary", or a date.
        """
    let session = ChatSession(
        container,
        instructions: instructions,
        generateParameters: GenerateParameters(
            maxTokens: 32, temperature: 0.3,
            repetitionPenalty: 1.15, repetitionContextSize: 64))
    let raw = try await session.respond(to: "Notes:\n\(notes)")
    return sanitizeTitle(raw)
}

/// Reduce a model's title output to one clean line: take the first non-empty
/// non-fence line, strip surrounding quotes / Markdown markers (both ends),
/// collapse whitespace, drop trailing sentence punctuation, strip a leading
/// "Meeting"/"Notes"/"Summary" token, and cap at 40 characters on a word
/// boundary. Returns "" when nothing usable remains.
func sanitizeTitle(_ raw: String) -> String {
    let firstLine = raw
        .replacingOccurrences(of: "\r\n", with: "\n")
        .components(separatedBy: "\n")
        .map { $0.trimmingCharacters(in: .whitespaces) }
        .first(where: { !$0.isEmpty && !$0.hasPrefix("```") }) ?? ""
    var s = firstLine
    // Strip the same marker set from BOTH ends so e.g. "**Budget Review**"
    // fully unwraps (a leading-only strip would leave the trailing "**").
    let markers = "#*->\"'`"
    while let f = s.first, markers.contains(f) { s.removeFirst() }
    s = s.trimmingCharacters(in: .whitespaces)
    while let l = s.last, markers.contains(l) { s.removeLast() }
    s = s.trimmingCharacters(in: .whitespaces)
    s = s.split(whereSeparator: { $0 == " " || $0 == "\t" }).joined(separator: " ")
    while let l = s.last, ".,;:".contains(l) { s.removeLast() }
    s = s.trimmingCharacters(in: .whitespaces)
    // Deterministically drop a leading "Meeting"/"Notes"/"Summary" token (a
    // stated title constraint the model sometimes violates), optionally
    // followed by ":"/"-"/whitespace. Loop so "Meeting Notes: X" -> "X". Strip
    // from the original-case `s` so the remainder keeps its casing.
    let bannedPrefixes = ["meeting", "notes", "summary"]
    var strippedPrefix = true
    while strippedPrefix {
        strippedPrefix = false
        for prefix in bannedPrefixes where s.lowercased().hasPrefix(prefix) {
            let rest = String(s.dropFirst(prefix.count))
            // Only strip if the token is a whole word (next char isn't a letter
            // or digit continuing it), so "Meetings Recap" is left untouched.
            if let next = rest.first, next.isLetter || next.isNumber { continue }
            var trimmed = rest
            while let f = trimmed.first, f == ":" || f == "-" || f == " " || f == "\t" {
                trimmed.removeFirst()
            }
            s = trimmed.trimmingCharacters(in: .whitespaces)
            strippedPrefix = true
            break
        }
    }
    let maxChars = 40
    if s.count > maxChars {
        let capped = String(s.prefix(maxChars))
        if let lastSpace = capped.lastIndex(of: " ") {
            s = String(capped[..<lastSpace]).trimmingCharacters(in: .whitespaces)
        } else {
            s = capped
        }
    }
    return s
}

/// Load the model once, generate notes, then a title from those notes.
func generateNotesAndTitle(transcript: String, modelsURL: URL) async throws -> NotesResult {
    let container = try await loadNotesModel(modelsURL: modelsURL)
    let notes = try await generateNotes(container: container, transcript: transcript)
    let title = (try? await generateTitle(container: container, notes: notes)) ?? ""
    return NotesResult(title: title, notes: notes)
}

/// Summarize one part of a meeting still in progress (issue #123). The host
/// keeps each part's summary and combines them into live notes after every
/// checkpoint, so each part is summarized exactly once.
func generateSummary(container: ModelContainer, part: String) async throws -> String {
    // Same wording as the Windows sidecar's `chunk_summary_prompt`, so a live
    // note reads the same on both platforms.
    let instructions = """
        You are preserving evidence from one chunk of a longer meeting transcript. Summarize only facts stated in this chunk. Retain decisions, commitments, action items, unresolved questions, and generic speaker labels. Be concise and do not add a preamble.
        """
    let session = ChatSession(
        container,
        instructions: instructions,
        generateParameters: GenerateParameters(
            maxTokens: 512, temperature: 0.3,
            repetitionPenalty: 1.15, repetitionContextSize: 64))
    let raw = try await session.respond(to: "Transcript chunk:\n\(part)")
    return stripCodeFence(raw)
}

/// Live notes from part summaries, in meeting order. Gemma 3 1B's 32K context
/// holds an hour of summaries at once, so this is one notes pass over them,
/// labelled the way the Windows sidecar labels its partial summaries.
func generateNotesFromSummaries(container: ModelContainer, summaries: [String]) async throws -> String {
    let joined = summaries.enumerated()
        .map { "Partial summary \($0.offset + 1):\n\($0.element)" }
        .joined(separator: "\n\n")
    return try await generateNotes(container: container, transcript: joined)
}

/// The host's summaries file: a JSON array of non-blank strings.
func readSummaries(_ path: String) throws -> [String] {
    let data = try Data(contentsOf: URL(fileURLWithPath: path))
    let summaries = try JSONDecoder().decode([String].self, from: data)
    if summaries.isEmpty {
        throw SidecarError(description: "no summaries to combine")
    }
    if summaries.contains(where: { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }) {
        throw SidecarError(description: "summaries must not be blank")
    }
    return summaries
}

/// The small notes model often wraps its whole answer in a ```markdown … ```
/// fence despite the prompt. Strip fence markers so `note.md` is raw Markdown:
/// if the content is fully wrapped, unwrap it; otherwise drop any stray fence
/// lines. Meeting notes never contain a legitimate code block, so removing all
/// ``` lines is safe here.
func stripCodeFence(_ raw: String) -> String {
    let normalized = raw.replacingOccurrences(of: "\r\n", with: "\n")
    let kept = normalized
        .components(separatedBy: "\n")
        .filter { !$0.trimmingCharacters(in: .whitespaces).hasPrefix("```") }
    return kept.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
}

// MARK: - Audio (stereo -> mono downmix before FluidAudio)

/// Downmix a multi-channel recording (mic on channel 0, system audio on
/// channel 1 — see `useRecorder.ts`) to mono by averaging channels, and
/// return the URL of the resulting file. Mono input is returned unchanged.
///
/// FluidAudio builds its internal `AVAudioConverter`s to a mono target
/// without a `channelMap`, and `AVAudioConverter` does not downmix on a
/// channel-count reduction without one — it silently keeps channel 0 and
/// drops the rest. Both `AsrManager.transcribe` and
/// `AudioConverter.resampleAudioFile` go through that conversion, so a
/// stereo file fed to either loses the entire system-audio side before it
/// reaches the model. Averaging the channels ourselves first, entirely with
/// AVFoundation, sidesteps that dependency defect.
func downmixToMonoIfNeeded(_ url: URL) throws -> URL {
    let file = try AVAudioFile(forReading: url)
    let format = file.processingFormat
    guard format.channelCount > 1 else { return url }

    guard
        let sourceBuffer = AVAudioPCMBuffer(
            pcmFormat: format, frameCapacity: AVAudioFrameCount(file.length)),
        let monoFormat = AVAudioFormat(
            commonFormat: .pcmFormatFloat32, sampleRate: format.sampleRate,
            channels: 1, interleaved: false),
        let monoBuffer = AVAudioPCMBuffer(
            pcmFormat: monoFormat, frameCapacity: AVAudioFrameCount(file.length)),
        let sourceChannels = sourceBuffer.floatChannelData,
        let monoChannel = monoBuffer.floatChannelData?[0]
    else {
        return url
    }
    try file.read(into: sourceBuffer)
    monoBuffer.frameLength = sourceBuffer.frameLength

    let channelCount = Int(format.channelCount)
    let frameCount = Int(sourceBuffer.frameLength)
    for frame in 0..<frameCount {
        var sum: Float = 0
        for channel in 0..<channelCount {
            sum += sourceChannels[channel][frame]
        }
        monoChannel[frame] = sum / Float(channelCount)
    }

    let outputURL = URL(fileURLWithPath: NSTemporaryDirectory())
        .appendingPathComponent(UUID().uuidString)
        .appendingPathExtension("caf")
    let outputFile = try AVAudioFile(
        forWriting: outputURL, settings: monoFormat.settings,
        commonFormat: .pcmFormatFloat32, interleaved: false)
    try outputFile.write(from: monoBuffer)
    return outputURL
}

// MARK: - Entry

let arguments = CommandLine.arguments

// Uses the system's translation models, so these take no --models.
if arguments.count > 1 && arguments[1] == "translate-languages" {
    runToCompletion {
        do {
            FileHandle.standardOutput.write(try JSONEncoder().encode(await Translator.languages()))
        } catch {
            fail("translate error: \(error)")
        }
    }
}
if arguments.count > 1 && arguments[1] == "translate" {
    runToCompletion {
        do {
            let input = try FileHandle.standardInput.readToEnd() ?? Data()
            let request = try JSONDecoder().decode(Translator.Request.self, from: input)
            FileHandle.standardOutput.write(
                try JSONEncoder().encode(await Translator.translate(request)))
        } catch {
            fail("translate error: \(error)")
        }
    }
}

guard let modelsPath = argValue("--models") else { fail("missing --models") }
let modelsURL = URL(fileURLWithPath: modelsPath)
// The STT models (ASR + diarizer) are downloaded and integrity-verified by the
// Rust app from the project CDN (see download_local_stt) and laid out where
// FluidAudio expects them, so this sidecar only LOADS them — it never downloads.
// Parakeet loads from `parakeet-tdt-0.6b-v3`; Qwen3 loads from
// `qwen3-asr-0.6b-4bit` + `qwen3-forcedaligner-0.6b-4bit` (see Qwen3Transcriber).
let asrDir = modelsURL.appendingPathComponent("parakeet-tdt-0.6b-v3")
let diarizerDir = modelsURL.appendingPathComponent("speaker-diarization")

let isNotes = arguments.count > 1 && arguments[1] == "notes"

if isNotes {
    // The merge mode this named was retired: the notes model could not update
    // notes in place. Fail rather than quietly write fresh notes.
    if arguments.contains("--previous-notes") { fail("--previous-notes is no longer supported") }
    let summarize = arguments.contains("--summarize")

    // Preview modes (issue #123) emit an empty title: the host titles a
    // recording once, from its full notes, after it stops.
    if let summariesPath = argValue("--summaries") {
        if summarize || argValue("--transcript") != nil {
            fail("--summaries cannot be combined with --summarize or --transcript")
        }
        let summaries: [String]
        do {
            summaries = try readSummaries(summariesPath)
        } catch {
            fail("notes read error: \(error)")
        }
        runToCompletion {
            do {
                let container = try await loadNotesModel(modelsURL: modelsURL)
                let notes = try await generateNotesFromSummaries(
                    container: container, summaries: summaries)
                FileHandle.standardOutput.write(
                    try JSONEncoder().encode(NotesResult(title: "", notes: notes)))
            } catch {
                fail("notes error: \(error)")
            }
        }
    }

    guard let transcriptPath = argValue("--transcript") else { fail("missing --transcript") }
    let transcript: String
    do {
        transcript = try String(contentsOf: URL(fileURLWithPath: transcriptPath), encoding: .utf8)
    } catch {
        fail("notes read error: \(error)")
    }
    if summarize {
        runToCompletion {
            do {
                let container = try await loadNotesModel(modelsURL: modelsURL)
                let summary = try await generateSummary(container: container, part: transcript)
                FileHandle.standardOutput.write(
                    try JSONEncoder().encode(NotesResult(title: "", notes: summary)))
            } catch {
                fail("notes error: \(error)")
            }
        }
    }
    runToCompletion {
        do {
            let result = try await generateNotesAndTitle(transcript: transcript, modelsURL: modelsURL)
            let data = try JSONEncoder().encode(result)
            FileHandle.standardOutput.write(data)
        } catch {
            fail("notes error: \(error)")
        }
    }
}

let asrModel = argValue("--asr-model") ?? "parakeet-tdt-0.6b-v3"
guard ["parakeet-tdt-0.6b-v3", "qwen3-asr-0.6b-4bit", TinyASREngine.modelId].contains(asrModel)
else {
    fail("unknown --asr-model: \(asrModel)")
}

if arguments.count > 1 && arguments[1] == "live" {
    runToCompletion {
        do {
            try await LiveServer.run(asrModel: asrModel, parakeetDir: asrDir, modelsURL: modelsURL)
        } catch {
            fail("live error: \(error)")
        }
    }
}

guard let audioPath = argValue("--audio") else { fail("missing --audio") }
let audioURL = URL(fileURLWithPath: audioPath)

runToCompletion {
    do {
        let audioForTranscription = try downmixToMonoIfNeeded(audioURL)
        defer {
            if audioForTranscription != audioURL {
                try? FileManager.default.removeItem(at: audioForTranscription)
            }
        }

        if asrModel == TinyASREngine.modelId {
            let result = try transcribeTinyASR(audio: audioForTranscription, modelsURL: modelsURL)
            FileHandle.standardOutput.write(try JSONEncoder().encode(result))
            return
        }

        let result: OutResult
        if asrModel == "qwen3-asr-0.6b-4bit" {
            // 16 kHz mono Float samples, shared by Qwen3 and the diarizer.
            let samples = try AudioConverter().resampleAudioFile(audioForTranscription)
            let qwen = try await Qwen3Transcriber.transcribe(samples: samples, modelsURL: modelsURL)

            let diarizerModels = try await DiarizerModels.downloadIfNeeded(to: diarizerDir)
            let diarizer = DiarizerManager()
            diarizer.initialize(models: diarizerModels)
            let diarization = try diarizer.performCompleteDiarization(samples, sampleRate: 16000)

            result = mergeTimedWords(
                words: qwen.words, fullText: qwen.text,
                duration: Double(samples.count) / 16000.0, language: qwen.language,
                render: renderQwen3, diarization: diarization.segments,
                assignGapWordsToNearestTurn: true)
        } else {
            // ASR: load models and transcribe (resampling handled internally).
            let asrModels = try await AsrModels.load(from: asrDir, version: .v3)
            let asrManager = AsrManager()
            try await asrManager.loadModels(asrModels)
            var decoderState = try TdtDecoderState()
            let asrResult = try await asrManager.transcribe(
                audioForTranscription, decoderState: &decoderState)

            // Diarization: needs 16 kHz mono Float samples.
            let samples = try AudioConverter().resampleAudioFile(audioForTranscription)
            let diarizerModels = try await DiarizerModels.downloadIfNeeded(to: diarizerDir)
            let diarizer = DiarizerManager()
            diarizer.initialize(models: diarizerModels)
            let diarization = try diarizer.performCompleteDiarization(samples, sampleRate: 16000)

            result = mergeSegments(asr: asrResult, diarization: diarization.segments)
        }
        let data = try JSONEncoder().encode(result)
        FileHandle.standardOutput.write(data)
    } catch {
        fail("transcribe error: \(error)")
    }
}
