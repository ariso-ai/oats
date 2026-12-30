import AVFoundation
import XCTest

@testable import TinyASRTranscription

/// Runs the real library. The recognition test needs the installed model
/// files: set `ARISO_TINYASR_MODELS` to a `tinyasr-en-ru-uk` directory.
final class TinyASRIntegrationTests: XCTestCase {
    func testMissingModelDirThrowsMissingFile() {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("tinyasr-missing-\(UUID().uuidString)")
        XCTAssertThrowsError(try TinyASREngine(modelDir: dir)) { error in
            guard case TinyASRError.missingFile(let path) = error else {
                return XCTFail("expected missingFile, got \(error)")
            }
            XCTAssertTrue(path.hasPrefix(dir.path), path)
            XCTAssertTrue("\(error)".contains(path))
        }
    }

    func testRecognitionFailedDescription() {
        XCTAssertEqual(
            "\(TinyASRError.recognitionFailed("no such language: xx"))",
            "tinyasr recognition failed: no such language: xx")
    }

    func testEmptySliceRecognizesNothing() throws {
        guard let models = ProcessInfo.processInfo.environment["ARISO_TINYASR_MODELS"] else {
            throw XCTSkip("set ARISO_TINYASR_MODELS to run against the real model")
        }
        let engine = try TinyASREngine(modelDir: URL(fileURLWithPath: models))
        XCTAssertEqual(try engine.recognize([], language: "en", padSeconds: 1), [])
        XCTAssertEqual(engine.speechSeconds([]), 0)
    }

    func testLeadingSpeechRecognized() throws {
        guard let models = ProcessInfo.processInfo.environment["ARISO_TINYASR_MODELS"] else {
            throw XCTSkip("set ARISO_TINYASR_MODELS to run against the real model")
        }
        // A lone "Hi." at t = 0 followed by a pause: the case the plain
        // full-context pass drops (needs the pad and the gap recovery).
        let samples = try synthesize("Hi. [[slnc 3000]] Can you hear me now?")
        let engine = try TinyASREngine(modelDir: URL(fileURLWithPath: models))
        let language = engine.detectLanguage(samples[...], fallback: "en")
        XCTAssertEqual(language, "en")
        let words = try TinyASRRecovery.transcribe(
            samples: samples, language: language, recognizer: engine, meter: engine)
        let text = words.map(\.text).joined(separator: " ")
        XCTAssertTrue(text.lowercased().hasPrefix("hi"), text)
        XCTAssertLessThan(try XCTUnwrap(words.first).start, 0.5, "\(words)")
        XCTAssertTrue(text.lowercased().contains("hear"), text)
    }

    /// Speak `text` with the system voice into 16 kHz mono float samples,
    /// with the voice's leading silence trimmed so speech starts at ~0 s.
    private func synthesize(_ text: String) throws -> [Float] {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("tinyasr-it-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let aiff = dir.appendingPathComponent("speech.aiff")
        let wav = dir.appendingPathComponent("speech.wav")
        try run("/usr/bin/say", ["-v", "Daniel", "-o", aiff.path, text])
        try run("/usr/bin/afconvert", ["-f", "WAVE", "-d", "LEF32@16000", "-c", "1", aiff.path, wav.path])

        let file = try AVAudioFile(forReading: wav)
        let buffer = try XCTUnwrap(
            AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)))
        try file.read(into: buffer)
        let all = Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
        let first = all.firstIndex { abs($0) > 0.003 } ?? 0
        return Array(all[first...])
    }

    private func run(_ tool: String, _ args: [String]) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: tool)
        process.arguments = args
        try process.run()
        process.waitUntilExit()
        XCTAssertEqual(process.terminationStatus, 0, "\(tool) failed")
    }
}
