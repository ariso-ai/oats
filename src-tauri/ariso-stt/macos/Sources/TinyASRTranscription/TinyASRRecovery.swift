import Foundation

/// One recognized word: TinyASR words carry their own punctuation and no
/// leading space, so a run of them renders joined with single spaces.
public struct TinyWord: Codable, Equatable {
    public var text: String
    public var start: Double
    public var end: Double

    public init(text: String, start: Double, end: Double) {
        self.text = text
        self.start = start
        self.end = end
    }
}

/// One full-context recognition of a stretch of 16 kHz mono audio.
public protocol TinyRecognizer {
    /// Recognize `samples` with `padSeconds` of silence before and after.
    /// Word times are in the slice's own time (0 = `samples.startIndex`): the
    /// leading pad is already subtracted and times are clamped to ≥ 0.
    func recognize(_ samples: ArraySlice<Float>, language: String, padSeconds: Double) throws
        -> [TinyWord]
}

/// How much speech a voice-activity detector hears in a stretch of audio.
public protocol SpeechMeter {
    func speechSeconds(_ samples: ArraySlice<Float>) -> Double
}

/// TinyASR's full-context pass sometimes emits no words for a short utterance
/// isolated by silence (at the start of the audio, or after a pause). This
/// pads every recognition with silence and re-recognizes, on its own, any
/// stretch between recognized words that still holds speech. See
/// docs/superpowers/specs/2026-12-30-tinyasr-speech-model-design.md.
public enum TinyASRRecovery {
    /// The languages of the `tinyasr-en-ru-uk` model, for `tinylid_detect`.
    public static let candidates = "en,ru,uk"

    static let sampleRate = 16000.0
    /// Silence before and after the main recognition.
    static let padSeconds = 1.0
    /// TinyASR word ends are often only ~40 ms after the start, so a gap
    /// begins this long after the previous word's reported end…
    static let tailMargin = 0.6
    /// …and ends this long before the next word's start.
    static let headMargin = 0.15
    static let minGapSeconds = 0.5
    static let minSpeechSeconds = 0.2
    /// −40 dBFS RMS over 20 ms frames.
    static let energyThreshold: Float = 0.01
    static let frameSamples = 320
    /// (context kept around the energetic span, silence pad), tried in order
    /// until one returns words.
    static let attempts: [(context: Double, pad: Double)] = [(0.15, 1.0), (0.6, 1.0), (0.05, 2.0)]

    /// Recognize `samples` (16 kHz mono) into time-ordered words in recording
    /// time, each clamped to `[0, duration]` with `start <= end`.
    public static func transcribe(
        samples: [Float], language: String, recognizer: TinyRecognizer, meter: SpeechMeter
    ) throws -> [TinyWord] {
        let duration = Double(samples.count) / sampleRate
        let words = clamp(
            try recognizer.recognize(samples[...], language: language, padSeconds: padSeconds),
            duration: duration)

        var recovered: [TinyWord] = []
        for gap in gaps(words: words, duration: duration) {
            let lo = max(0, Int(gap.start * sampleRate))
            let hi = min(samples.count, Int(gap.end * sampleRate))
            guard lo < hi, meter.speechSeconds(samples[lo..<hi]) >= minSpeechSeconds,
                let (first, last) = energeticSpan(samples, from: lo, to: hi)
            else { continue }
            for attempt in attempts {
                let context = Int(attempt.context * sampleRate)
                let from = max(lo, first - context)
                let to = min(hi, last + context)
                let offset = Double(from) / sampleRate
                let found = try recognizer.recognize(
                    samples[from..<to], language: language, padSeconds: attempt.pad
                ).map { TinyWord(text: $0.text, start: $0.start + offset, end: $0.end + offset) }
                guard !found.isEmpty else { continue }
                recovered += found.filter {
                    let mid = ($0.start + $0.end) / 2
                    return mid >= gap.start && mid <= gap.end
                }
                break
            }
        }

        // Stable time order: ties keep main-pass words first.
        return clamp(words + recovered, duration: duration)
            .enumerated()
            .sorted { ($0.element.start, $0.offset) < ($1.element.start, $1.offset) }
            .map(\.element)
    }

    /// Stretches between recognized words (and before the first / after the
    /// last) long enough to hold a missed utterance: starting `tailMargin`
    /// after a word's end, ending `headMargin` before the next word's start,
    /// at least `minGapSeconds` long.
    public static func gaps(words: [TinyWord], duration: Double) -> [(start: Double, end: Double)] {
        var result: [(start: Double, end: Double)] = []
        var cursor = 0.0
        var afterWord = false
        func add(_ start: Double, _ end: Double) {
            if end - start >= minGapSeconds { result.append((start, end)) }
        }
        for word in words.sorted(by: { $0.start < $1.start }) {
            add(afterWord ? cursor + tailMargin : cursor, word.start - headMargin)
            cursor = afterWord ? max(cursor, word.end) : word.end
            afterWord = true
        }
        add(afterWord ? cursor + tailMargin : cursor, duration)
        return result
    }

    /// The first and last sample (exclusive) of the 20 ms frames in
    /// `samples[from..<to]` whose RMS is above −40 dBFS; nil if none is.
    public static func energeticSpan(_ samples: [Float], from: Int, to: Int) -> (Int, Int)? {
        var first: Int?
        var last = 0
        var k = max(0, from)
        let end = min(samples.count, to)
        while k + frameSamples <= end {
            var energy: Float = 0
            for j in k..<(k + frameSamples) { energy += samples[j] * samples[j] }
            if (energy / Float(frameSamples)).squareRoot() > energyThreshold {
                if first == nil { first = k }
                last = k + frameSamples
            }
            k += frameSamples
        }
        return first.map { ($0, last) }
    }

    /// The detected language, or `previous` when detection heard no speech.
    public static func chooseLanguage(detected: String?, previous: String) -> String {
        guard let detected, !detected.isEmpty else { return previous }
        return detected
    }

    /// Words of a recognition that had `padSeconds` of silence before (and
    /// after) the audio, moved to the audio's own time: the pad subtracted,
    /// then clamped to `[0, duration]` with `start <= end`.
    public static func unpad(_ words: [TinyWord], padSeconds: Double, duration: Double)
        -> [TinyWord]
    {
        clamp(
            words.map {
                TinyWord(text: $0.text, start: $0.start - padSeconds, end: $0.end - padSeconds)
            },
            duration: duration)
    }

    static func clamp(_ words: [TinyWord], duration: Double) -> [TinyWord] {
        words.map {
            let start = min(max(0, $0.start), duration)
            let end = min(max(start, $0.end), duration)
            return TinyWord(text: $0.text, start: start, end: end)
        }
    }
}
