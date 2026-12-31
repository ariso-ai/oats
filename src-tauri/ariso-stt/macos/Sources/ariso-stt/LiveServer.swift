import FluidAudio
import Foundation
import MLX
import MLXAudioSTT
import TinyASRTranscription

/// `ariso-stt live`: transcribe many short pieces of one recording without
/// reloading the model for each. The host decides where to cut the audio.
///
/// stdin:  repeated frames of [u32 LE byte count][Int16 LE mono 16 kHz samples]
/// stdout: one JSON line per event: `{"ready":true}` once the model is loaded,
///         then exactly one `{"text":"…"}` or `{"error":"…"}` per frame
///
/// EOF on stdin ends the process, so it can never outlive the host. Output is
/// text only: speaker labels need the whole recording and come from the full
/// pass after Stop.
enum LiveServer {
    struct Reply: Encodable {
        var ready: Bool?
        var text: String?
        var error: String?
    }

    /// Larger than any piece the host sends; a bigger count means a corrupt stream.
    static let maxFrameBytes = 16000 * 2 * 120
    /// Parakeet rejects very short input, so pieces are zero-padded to 1 s.
    static let minSamples = 16000

    static func run(asrModel: String, parakeetDir: URL, modelsURL: URL) async throws {
        // The libraries `print` progress. Keep the real stdout for replies only.
        fflush(stdout)
        let replies = FileHandle(fileDescriptor: dup(STDOUT_FILENO), closeOnDealloc: true)
        dup2(STDERR_FILENO, STDOUT_FILENO)

        let transcribe: ([Float]) async throws -> String
        if asrModel == "qwen3-asr-0.6b-4bit" {
            let asr = try await Qwen3ASRModel.fromModelDirectory(
                modelsURL.appendingPathComponent(Qwen3Transcriber.asrDir))
            transcribe = { samples in
                defer { Memory.clearCache() }
                let seconds = Float(samples.count) / Float(Qwen3Transcriber.sampleRate)
                let budget = Qwen3Transcriber.baseTokens
                    + Int(seconds * Qwen3Transcriber.tokensPerSecond)
                let out = asr.generate(
                    audio: MLXArray(samples), maxTokens: budget, language: nil, chunkDuration: 600)
                return Qwen3Transcriber.collapseLoops(stripControlTags(out.text))
            }
        } else if asrModel == TinyASREngine.modelId {
            let engine = try TinyASREngine(
                modelDir: modelsURL.appendingPathComponent(TinyASREngine.modelId))
            // Keep the last detected language while a piece holds no speech.
            var language = "en"
            transcribe = { samples in
                guard !samples.isEmpty else { return "" }
                language = engine.detectLanguage(samples[...], fallback: language)
                return try TinyASRRecovery.transcribe(
                    samples: samples, language: language, recognizer: engine, meter: engine
                ).map(\.text).joined(separator: " ")
            }
        } else {
            let models = try await AsrModels.load(from: parakeetDir, version: .v3)
            let manager = AsrManager()
            try await manager.loadModels(models)
            transcribe = { samples in
                // Fresh state per piece: a draft is re-read from its start as it grows.
                var state = try TdtDecoderState()
                return try await manager.transcribe(samples, decoderState: &state).text
            }
        }
        try send(Reply(ready: true), to: replies)

        while let samples = try readFrame(FileHandle.standardInput) {
            do {
                let padded = samples + [Float](repeating: 0, count: max(0, minSamples - samples.count))
                let text = try await transcribe(padded)
                try send(
                    Reply(text: text.trimmingCharacters(in: .whitespacesAndNewlines)), to: replies)
            } catch {
                try send(Reply(error: "\(error)"), to: replies)
            }
        }
    }

    /// On audio cut mid-word Qwen3 sometimes restarts its own output format,
    /// e.g. "<|im_start|>language English<asr_text>Hello"; keep only the speech.
    static func stripControlTags(_ text: String) -> String {
        let spoken = text.range(of: "<asr_text>", options: .backwards)
            .map { String(text[$0.upperBound...]) } ?? text
        return spoken.replacingOccurrences(
            of: "<\\|[^|>]*\\|>", with: "", options: .regularExpression)
    }

    static func send(_ reply: Reply, to handle: FileHandle) throws {
        var data = try JSONEncoder().encode(reply)
        data.append(0x0A)
        try handle.write(contentsOf: data)
    }

    /// The next frame's samples, or nil once the host has closed stdin.
    static func readFrame(_ handle: FileHandle) throws -> [Float]? {
        guard let header = try readExactly(4, handle) else { return nil }
        let count = header.enumerated().reduce(0) { $0 | Int($1.element) << (8 * $1.offset) }
        guard count <= maxFrameBytes, count % 2 == 0 else {
            throw NSError(domain: "ariso-stt", code: 1, userInfo: [
                NSLocalizedDescriptionKey: "invalid live frame of \(count) bytes"])
        }
        guard let body = try readExactly(count, handle) else { return nil }
        return body.withUnsafeBytes { raw in
            (0..<count / 2).map {
                Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: $0 * 2, as: Int16.self)))
                    / 32768
            }
        }
    }

    static func readExactly(_ count: Int, _ handle: FileHandle) throws -> Data? {
        var data = Data()
        while data.count < count {
            guard let part = try handle.read(upToCount: count - data.count), !part.isEmpty else {
                return nil
            }
            data.append(part)
        }
        return data
    }
}
