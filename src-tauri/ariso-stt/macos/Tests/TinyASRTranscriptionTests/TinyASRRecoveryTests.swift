import XCTest

@testable import TinyASRTranscription

private let rate = 16000.0

/// One spoken unit in a synthetic recording.
private struct Utterance {
    let text: String
    let start: Double
    let end: Double
    /// Short and surrounded by silence: the full-context pass drops it unless
    /// the recognized slice starts within 1 s of it (as TinyASR does).
    var isolated = false
}

/// Tone where the utterances are, silence elsewhere.
private func samples(_ utterances: [Utterance], duration: Double) -> [Float] {
    var out = [Float](repeating: 0, count: Int(duration * rate))
    for u in utterances {
        for i in Int(u.start * rate)..<min(out.count, Int(u.end * rate)) {
            out[i] = 0.1 * Float(sin(Double(i) * 2 * Double.pi * 220 / rate))
        }
    }
    return out
}

/// Scripted stand-in for the TinyASR library: emits each utterance whose
/// midpoint is in the slice, in the slice's own time, except that it drops an
/// utterance right at the slice start unless padded by ≥ 1 s of silence, and
/// an isolated utterance unless the slice starts within 1 s of it.
private final class FakeRecognizer: TinyRecognizer {
    let utterances: [Utterance]
    var calls: [(start: Double, end: Double, pad: Double)] = []

    init(_ utterances: [Utterance]) { self.utterances = utterances }

    func recognize(_ samples: ArraySlice<Float>, language: String, padSeconds: Double) throws
        -> [TinyWord]
    {
        let sliceStart = Double(samples.startIndex) / rate
        let sliceEnd = Double(samples.endIndex) / rate
        calls.append((sliceStart, sliceEnd, padSeconds))
        return utterances.compactMap { u in
            let mid = (u.start + u.end) / 2
            guard mid >= sliceStart, mid < sliceEnd else { return nil }
            let offset = u.start - sliceStart
            if offset < 0.3 && padSeconds < 1 { return nil }
            if u.isolated && offset > 1.0 { return nil }
            return TinyWord(
                text: u.text, start: max(0, u.start - sliceStart), end: u.end - sliceStart)
        }
    }
}

/// Counts samples above a small amplitude as speech.
private struct LoudnessMeter: SpeechMeter {
    func speechSeconds(_ samples: ArraySlice<Float>) -> Double {
        Double(samples.filter { abs($0) > 0.001 }.count) / rate
    }
}

private struct DeafMeter: SpeechMeter {
    func speechSeconds(_ samples: ArraySlice<Float>) -> Double { 0 }
}

final class TinyASRRecoveryTests: XCTestCase {
    func testLeadingUtteranceKeptAndShiftedBack() throws {
        let script = [
            Utterance(text: "Hi.", start: 0.0, end: 0.4),
            Utterance(text: "There.", start: 0.6, end: 1.2),
        ]
        let recognizer = FakeRecognizer(script)
        let words = try TinyASRRecovery.transcribe(
            samples: samples(script, duration: 3), language: "en", recognizer: recognizer,
            meter: LoudnessMeter())
        XCTAssertEqual(words.map(\.text), ["Hi.", "There."])
        XCTAssertEqual(words[0].start, 0.0, accuracy: 0.05)
        XCTAssertEqual(words[0].end, 0.4, accuracy: 0.05)
        XCTAssertEqual(recognizer.calls.first?.pad, 1.0)
    }

    func testUtteranceAfterPauseRecoveredByGapPass() throws {
        let script = [
            Utterance(text: "Hello", start: 0.2, end: 0.8),
            Utterance(text: "Hi.", start: 4.0, end: 4.4, isolated: true),
            Utterance(text: "Again.", start: 7.0, end: 7.6),
        ]
        let words = try TinyASRRecovery.transcribe(
            samples: samples(script, duration: 9), language: "en",
            recognizer: FakeRecognizer(script), meter: LoudnessMeter())
        XCTAssertEqual(words.map(\.text), ["Hello", "Hi.", "Again."])
        XCTAssertEqual(words[1].start, 4.0, accuracy: 0.05)
        XCTAssertEqual(words[1].end, 4.4, accuracy: 0.05)
    }

    func testSilentGapNotRetried() throws {
        let script = [
            Utterance(text: "Hello", start: 0.2, end: 0.8),
            Utterance(text: "Hi.", start: 4.0, end: 4.4, isolated: true),
        ]
        let recognizer = FakeRecognizer(script)
        let words = try TinyASRRecovery.transcribe(
            samples: samples(script, duration: 6), language: "en", recognizer: recognizer,
            meter: DeafMeter())
        XCTAssertEqual(words.map(\.text), ["Hello"])
        XCTAssertEqual(recognizer.calls.count, 1)
    }

    func testWordsClampedToDuration() throws {
        struct Overshoot: TinyRecognizer {
            func recognize(_ samples: ArraySlice<Float>, language: String, padSeconds: Double)
                throws -> [TinyWord]
            {
                [TinyWord(text: "late", start: 1.9, end: 2.7),
                 TinyWord(text: "beyond", start: 2.5, end: 3.0)]
            }
        }
        let words = try TinyASRRecovery.transcribe(
            samples: [Float](repeating: 0, count: 32000), language: "en",
            recognizer: Overshoot(), meter: DeafMeter())
        XCTAssertEqual(words.count, 2)
        for w in words {
            XCTAssertGreaterThanOrEqual(w.start, 0)
            XCTAssertLessThanOrEqual(w.end, 2.0)
            XCTAssertLessThanOrEqual(w.start, w.end)
        }
        XCTAssertEqual(words[0].start, 1.9, accuracy: 1e-9)
    }

    func testUnpadShiftsBackByPad() {
        let words = TinyASRRecovery.unpad(
            [TinyWord(text: "Hi.", start: 1.0, end: 1.4)], padSeconds: 1, duration: 3)
        XCTAssertEqual(words.count, 1)
        XCTAssertEqual(words[0].text, "Hi.")
        XCTAssertEqual(words[0].start, 0.0, accuracy: 1e-9)
        XCTAssertEqual(words[0].end, 0.4, accuracy: 1e-9)
    }

    func testUnpadClampsLeadingPadToZero() {
        let words = TinyASRRecovery.unpad(
            [TinyWord(text: "uh", start: 0.5, end: 0.8)], padSeconds: 1, duration: 3)
        XCTAssertEqual(words[0].start, 0)
        XCTAssertEqual(words[0].end, 0)
    }

    func testUnpadClampsTrailingPadToDuration() {
        let words = TinyASRRecovery.unpad(
            [TinyWord(text: "end.", start: 3.6, end: 4.2)], padSeconds: 1, duration: 2)
        XCTAssertEqual(words[0].start, 2.0, accuracy: 1e-9)
        XCTAssertEqual(words[0].end, 2.0, accuracy: 1e-9)
        let straddling = TinyASRRecovery.unpad(
            [TinyWord(text: "so", start: 2.8, end: 3.5)], padSeconds: 1, duration: 2)
        XCTAssertEqual(straddling[0].start, 1.8, accuracy: 1e-9)
        XCTAssertEqual(straddling[0].end, 2.0, accuracy: 1e-9)
    }

    func testGapsBetweenWords() {
        let words = [
            TinyWord(text: "a", start: 0.0, end: 0.4),
            TinyWord(text: "b", start: 3.0, end: 3.4),
            TinyWord(text: "c", start: 3.5, end: 3.6),
        ]
        let gaps = TinyASRRecovery.gaps(words: words, duration: 6)
        XCTAssertEqual(gaps.count, 2)
        XCTAssertEqual(gaps[0].start, 1.0, accuracy: 1e-9)
        XCTAssertEqual(gaps[0].end, 2.85, accuracy: 1e-9)
        XCTAssertEqual(gaps[1].start, 4.2, accuracy: 1e-9)
        XCTAssertEqual(gaps[1].end, 6.0, accuracy: 1e-9)

        let empty = TinyASRRecovery.gaps(words: [], duration: 2)
        XCTAssertEqual(empty.count, 1)
        XCTAssertEqual(empty[0].start, 0)
        XCTAssertEqual(empty[0].end, 2)
        XCTAssertTrue(TinyASRRecovery.gaps(words: [], duration: 0.3).isEmpty)
    }

    func testEnergeticSpan() {
        let audio = samples([Utterance(text: "x", start: 1.0, end: 1.5)], duration: 3)
        let span = TinyASRRecovery.energeticSpan(audio, from: 0, to: audio.count)
        XCTAssertNotNil(span)
        XCTAssertEqual(Double(span!.0) / rate, 1.0, accuracy: 0.03)
        XCTAssertEqual(Double(span!.1) / rate, 1.5, accuracy: 0.03)
        XCTAssertNil(TinyASRRecovery.energeticSpan(audio, from: 0, to: 16000))
    }

    func testChooseLanguageKeepsPreviousOnNoSpeech() {
        XCTAssertEqual(TinyASRRecovery.chooseLanguage(detected: nil, previous: "ru"), "ru")
        XCTAssertEqual(TinyASRRecovery.chooseLanguage(detected: "", previous: "uk"), "uk")
        XCTAssertEqual(TinyASRRecovery.chooseLanguage(detected: "uk", previous: "en"), "uk")
        XCTAssertEqual(TinyASRRecovery.candidates, "en,ru,uk")
    }
}
