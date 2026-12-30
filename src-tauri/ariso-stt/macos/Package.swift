// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "ariso-stt",
    platforms: [.macOS(.v14)],
    dependencies: [
        .package(url: "https://github.com/FluidInference/FluidAudio.git", from: "0.14.8"),
        .package(url: "https://github.com/ml-explore/mlx-swift-lm.git", from: "3.31.3"),
        // mlx-swift-lm 3.x is provider-agnostic: the HuggingFace downloader and
        // tokenizer live in these packages, wired in via the MLXHuggingFace macros.
        .package(url: "https://github.com/huggingface/swift-huggingface", from: "0.9.0"),
        .package(url: "https://github.com/huggingface/swift-transformers", from: "1.3.0"),
        .package(url: "https://github.com/Blaizzy/mlx-audio-swift", exact: "0.1.3")
    ],
    targets: [
        .executableTarget(
            name: "ariso-stt",
            dependencies: [
                .product(name: "FluidAudio", package: "FluidAudio"),
                .product(name: "MLXLLM", package: "mlx-swift-lm"),
                .product(name: "MLXLMCommon", package: "mlx-swift-lm"),
                .product(name: "MLXHuggingFace", package: "mlx-swift-lm"),
                .product(name: "HuggingFace", package: "swift-huggingface"),
                .product(name: "Tokenizers", package: "swift-transformers"),
                .product(name: "MLXAudioSTT", package: "mlx-audio-swift"),
                .product(name: "MLXAudioCore", package: "mlx-audio-swift"),
                "TinyASRTranscription"
            ]
        ),
        // TinyASR (dkaraush/tinyasr @ c2e03f26442a, library API 10): prebuilt
        // static library, universal arm64 + x86_64, with tinyasr.h / tinylid.h.
        .binaryTarget(
            name: "CTinyASR",
            url: "https://pub-dd2807d512d34e55b8a863f675ea8e6e.r2.dev/libs/tinyasr/c2e03f26442a-universal/TinyASR.xcframework.zip",
            checksum: "01f726d4da97542d8711cba17b807753114506370350c192a424f42919ad0706"
        ),
        .target(name: "TinyASRTranscription", dependencies: ["CTinyASR"]),
        .testTarget(name: "TinyASRTranscriptionTests", dependencies: ["TinyASRTranscription"])
    ]
)
