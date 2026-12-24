import Foundation
import FoundationModels
import NaturalLanguage
import Translation

/// `ariso-stt translate`: translate transcript lines with Apple's on-device
/// Translation framework. One JSON request on stdin, one JSON reply on stdout.
/// Text travels on stdin so it never shows up in the process list.
///
/// `ariso-stt translate-languages`: the possible targets, as a JSON array.
/// Empty unless Apple Intelligence is available and switched on, whose models
/// translate without the user having to download languages.
enum Translator {
    struct Request: Decodable {
        let target: String
        let texts: [String]
        /// Transcript around `texts`, to tell the language of very short lines.
        let context: String?
    }

    struct Reply: Encodable {
        /// Aligned with the request. Null: already in the target language, or
        /// it could not be translated.
        var texts: [String?]
        /// Source languages the user has to install before this can work.
        var needsDownload: [String]
    }

    /// Longest stretch handed to the framework at once.
    static let maxPieceLength = 600
    /// Repetitive input can keep the model going indefinitely.
    static let pieceTimeout: TimeInterval = 15
    static let minConfidence = 0.8

    static func languages() async -> [String] {
        guard #available(macOS 26.0, *),
            case .available = SystemLanguageModel.default.availability
        else { return [] }
        // Regional variants ("de-AT") collapse into one entry per language and
        // script, which keeps Simplified and Traditional Chinese apart.
        let ids = await availability().supportedLanguages.map(targetID)
        return Set(ids).sorted()
    }

    static func targetID(_ language: Locale.Language) -> String {
        let code = language.languageCode?.identifier ?? language.minimalIdentifier
        guard code == "zh", let script = script(of: language) else { return code }
        return "\(code)-\(script)"
    }

    static func script(of language: Locale.Language) -> String? {
        Locale.Language(identifier: language.maximalIdentifier).script?.identifier
    }

    static func translate(_ request: Request) async -> Reply {
        var reply = Reply(texts: request.texts.map { _ in nil }, needsDownload: [])
        guard #available(macOS 26.0, *) else { return reply }

        let target = Locale.Language(identifier: request.target)
        let targetID = targetID(target)
        let surrounding = detect(
            ([request.context ?? ""] + request.texts).joined(separator: "\n"), confidence: 0)
        let availability = availability()
        var statuses: [String: LanguageAvailability.Status] = [:]
        var sessions: [String: TranslationSession] = [:]

        for (index, text) in request.texts.enumerated() {
            guard let source = detect(text, confidence: minConfidence) ?? surrounding else { continue }
            let id = Self.targetID(source)
            if id == targetID { continue }
            if statuses[id] == nil {
                statuses[id] = await availability.status(from: source, to: target)
            }
            switch statuses[id] {
            case .installed: break
            case .supported:
                if !reply.needsDownload.contains(id) { reply.needsDownload.append(id) }
                continue
            default: continue
            }

            var translated: [String] = []
            for piece in pieces(of: text) {
                let session = sessions[id]
                    ?? session(from: source, to: target)
                sessions[id] = session
                guard let result = await run(session, piece) else {
                    // The session may still be busy with it; start a fresh one.
                    session.cancel()
                    sessions[id] = nil
                    translated = []
                    break
                }
                translated.append(result)
            }
            if !translated.isEmpty {
                let unspaced = ["zh", "ja", "th"].contains(target.languageCode?.identifier ?? "")
                reply.texts[index] = translated.joined(separator: unspaced ? "" : " ")
            }
        }
        return reply
    }

    // Ask for the Apple Intelligence models: the default varies with how the
    // binary was built. Before macOS 26.4 there is no choice, and the languages
    // may have to be downloaded first.
    @available(macOS 26.0, *)
    static func availability() -> LanguageAvailability {
        if #available(macOS 26.4, *) {
            return LanguageAvailability(preferredStrategy: .highFidelity)
        }
        return LanguageAvailability()
    }

    @available(macOS 26.0, *)
    static func session(
        from source: Locale.Language, to target: Locale.Language
    ) -> TranslationSession {
        if #available(macOS 26.4, *) {
            return TranslationSession(
                installedSource: source, target: target, preferredStrategy: .highFidelity)
        }
        return TranslationSession(installedSource: source, target: target)
    }

    static func detect(_ text: String, confidence: Double) -> Locale.Language? {
        let recognizer = NLLanguageRecognizer()
        recognizer.processString(text)
        guard let best = recognizer.languageHypotheses(withMaximum: 1).first,
            best.key != .undetermined, best.value >= confidence
        else { return nil }
        return Locale.Language(identifier: best.key.rawValue)
    }

    /// Whole sentences, grouped up to `maxPieceLength`.
    static func pieces(of text: String) -> [String] {
        guard text.count > maxPieceLength else { return [text] }
        let tokenizer = NLTokenizer(unit: .sentence)
        tokenizer.string = text
        var pieces: [String] = []
        var current = ""
        tokenizer.enumerateTokens(in: text.startIndex..<text.endIndex) { range, _ in
            var sentence = text[range]
            if !current.isEmpty, current.count + sentence.count > maxPieceLength {
                pieces.append(current)
                current = ""
            }
            // Speech without punctuation can be one endless "sentence".
            while sentence.count > maxPieceLength {
                let head = sentence.prefix(maxPieceLength)
                let cut = head.lastIndex(of: " ") ?? head.endIndex
                pieces.append(String(sentence[..<cut]))
                sentence = sentence[cut...].drop(while: \.isWhitespace)
            }
            current += sentence
            return true
        }
        if !current.isEmpty { pieces.append(current) }
        return pieces.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    /// Nil on failure or timeout. Races a continuation instead of using a task
    /// group, which would wait for a stuck translation before returning.
    @available(macOS 26.0, *)
    static func run(_ session: TranslationSession, _ text: String) async -> String? {
        let race = Race()
        return await withCheckedContinuation { continuation in
            Task { await race.start(continuation) }
            Task {
                let result = try? await session.translate(text).targetText
                await race.finish(result)
            }
            Task {
                try? await Task.sleep(for: .seconds(pieceTimeout))
                await race.finish(nil)
            }
        }
    }

    /// Resumes a continuation with whichever result comes first.
    actor Race {
        private var continuation: CheckedContinuation<String?, Never>?
        private var result: String??

        func start(_ continuation: CheckedContinuation<String?, Never>) {
            if let result { continuation.resume(returning: result) } else { self.continuation = continuation }
        }

        func finish(_ value: String?) {
            guard result == nil else { return }
            result = .some(value)
            continuation?.resume(returning: value)
            continuation = nil
        }
    }
}
