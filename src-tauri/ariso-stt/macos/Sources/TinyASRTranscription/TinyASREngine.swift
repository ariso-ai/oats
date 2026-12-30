import CTinyASR
import Darwin
import Foundation

public enum TinyASRError: Error, CustomStringConvertible {
    /// A model file the host should have installed is not there.
    case missingFile(String)
    /// The library rejected a model file (its reason).
    case loadFailed(String)
    /// A recognition could not start or returned unreadable output.
    case recognitionFailed(String)

    public var description: String {
        switch self {
        case .missingFile(let path): return "tinyasr model file missing: \(path)"
        case .loadFailed(let reason): return "tinyasr load failed: \(reason)"
        case .recognitionFailed(let reason): return "tinyasr recognition failed: \(reason)"
        }
    }
}

/// The TinyASR library over the `tinyasr-en-ru-uk` model directory (installed
/// by the host): the recognizer, Silero VAD, and the tinylid language
/// identifier. Loads from disk only; never fetches anything. Not thread-safe.
public final class TinyASREngine: TinyRecognizer, SpeechMeter {
    /// The `--asr-model` id, and the model's directory under `--models`.
    public static let modelId = "tinyasr-en-ru-uk"
    public static let asrFile = "en-ru-uk.tzf"
    public static let vadFile = "silero_vad.onnx"
    public static let lidFile = "tinylid.bin"

    static let sampleRate = 16000.0
    private let models: OpaquePointer
    private let lid: OpaquePointer

    public init(modelDir: URL) throws {
        let asrPath = modelDir.appendingPathComponent(Self.asrFile).path
        let vadPath = modelDir.appendingPathComponent(Self.vadFile).path
        let lidPath = modelDir.appendingPathComponent(Self.lidFile).path
        for path in [asrPath, vadPath, lidPath] where !FileManager.default.fileExists(atPath: path) {
            throw TinyASRError.missingFile(path)
        }

        var err = [CChar](repeating: 0, count: 512)
        guard let models = tinyasr_load_file(asrPath, vadPath, &err, err.count) else {
            throw TinyASRError.loadFailed(Self.reason(err, or: "cannot load \(asrPath)"))
        }

        let lidData: Data
        let vadData: Data
        do {
            lidData = try Data(contentsOf: URL(fileURLWithPath: lidPath))
            vadData = try Data(contentsOf: URL(fileURLWithPath: vadPath))
        } catch {
            tinyasr_free(models)
            throw TinyASRError.loadFailed("\(error)")
        }
        guard let lid = lidData.withUnsafeBytes({ raw in
            tinylid_load(raw.bindMemory(to: UInt8.self).baseAddress, raw.count)
        }) else {
            tinyasr_free(models)
            throw TinyASRError.loadFailed("not a tinylid model: \(lidPath)")
        }
        let vadStatus = vadData.withUnsafeBytes { raw in
            tinylid_set_vad(lid, raw.bindMemory(to: UInt8.self).baseAddress, raw.count)
        }
        guard vadStatus == 0 else {
            tinylid_free(lid)
            tinyasr_free(models)
            throw TinyASRError.loadFailed("not a Silero VAD model: \(vadPath)")
        }

        tinyasr_set_threads(models, Self.performanceCores())
        self.models = models
        self.lid = lid
    }

    deinit {
        tinylid_free(lid)
        tinyasr_free(models)
    }

    /// The language spoken in `samples` among `TinyASRRecovery.candidates`
    /// (tinylid hears only the first 30 s of speech), or `fallback` when it
    /// hears no speech.
    public func detectLanguage(_ samples: ArraySlice<Float>, fallback: String) -> String {
        var out = [CChar](repeating: 0, count: 32)
        var p: Float = 0
        let status = samples.withUnsafeBufferPointer { buf in
            tinylid_detect(
                lid, buf.baseAddress, buf.count, TinyASRRecovery.candidates, &out, out.count, &p)
        }
        let detected = status == 1 ? String(cString: out) : nil
        return TinyASRRecovery.chooseLanguage(detected: detected, previous: fallback)
    }

    public func recognize(_ samples: ArraySlice<Float>, language: String, padSeconds: Double) throws
        -> [TinyWord]
    {
        // Nothing to recognize; also never hands the library a NULL buffer.
        guard !samples.isEmpty else { return [] }
        var err = [CChar](repeating: 0, count: 512)
        // beam 0: the library default (4); greedy drops far more speech.
        guard let file = tinyasr_file_new(models, language, 0, &err, err.count) else {
            throw TinyASRError.recognitionFailed(
                Self.reason(err, or: "cannot recognize in \(language)"))
        }
        defer { tinyasr_file_free(file) }

        var words: [TinyWord] = []
        var decodeError: Error?
        func drain() {
            while let json = tinyasr_file_next(file) {
                do {
                    words += try JSONDecoder().decode(
                        [TinyWord].self, from: Data(String(cString: json).utf8))
                } catch {
                    decodeError = decodeError ?? error
                }
            }
        }
        // Drain only once all audio (pad, speech, pad) is pushed, then after
        // finish, as the validated prototype does: draining between pushes
        // measurably changes the output (a gap re-recognition of a lone
        // "Hi." at t = 0 returned nothing that way).
        let silence = [Float](repeating: 0, count: Int(padSeconds * Self.sampleRate))
        silence.withUnsafeBufferPointer { tinyasr_file_push(file, $0.baseAddress, $0.count) }
        samples.withUnsafeBufferPointer { tinyasr_file_push(file, $0.baseAddress, $0.count) }
        silence.withUnsafeBufferPointer { tinyasr_file_push(file, $0.baseAddress, $0.count) }
        drain()
        tinyasr_file_finish(file)
        drain()
        if let decodeError {
            throw TinyASRError.recognitionFailed("unreadable recognizer output: \(decodeError)")
        }

        return TinyASRRecovery.unpad(
            words, padSeconds: padSeconds, duration: Double(samples.count) / Self.sampleRate)
    }

    public func speechSeconds(_ samples: ArraySlice<Float>) -> Double {
        guard !samples.isEmpty else { return 0 }
        var out = [Float](repeating: 0, count: samples.count)
        let written = samples.withUnsafeBufferPointer {
            tinylid_speech(lid, $0.baseAddress, $0.count, &out)
        }
        return Double(max(0, written)) / Self.sampleRate
    }

    /// The performance-core count, as the library's header recommends on Apple.
    static func performanceCores() -> UInt32 {
        var cores: Int32 = 0
        var size = MemoryLayout<Int32>.size
        guard sysctlbyname("hw.perflevel0.physicalcpu", &cores, &size, nil, 0) == 0, cores > 0
        else { return 1 }
        return UInt32(cores)
    }

    private static func reason(_ err: [CChar], or fallback: String) -> String {
        let text = String(cString: err)
        return text.isEmpty ? fallback : text
    }
}
