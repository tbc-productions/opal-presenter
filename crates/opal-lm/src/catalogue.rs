//! What Opal downloads for the language model: the engine (llama.cpp's
//! server, MIT) for this computer, and the built-in model (Phi-4-mini,
//! MIT). Each is pinned to one release and checked against its SHA-256.

/// A file to download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    /// Where it comes from.
    pub url: &'static str,
    /// Its size in bytes.
    pub bytes: u64,
    /// Its SHA-256, in lower-case hex.
    pub sha256: &'static str,
}

/// The llama.cpp release the engine comes from.
pub const ENGINE_RELEASE: &str = "b13001";

/// The engine for this computer: a `.tar.gz` on macOS and Linux, a `.zip`
/// on Windows. None where llama.cpp publishes no build.
#[must_use]
pub fn engine() -> Option<Download> {
    macro_rules! engine {
        ($file:literal, $bytes:literal, $sha:literal) => {
            Download {
                url: concat!(
                    "https://github.com/ggml-org/llama.cpp/releases/download/b13001/",
                    $file
                ),
                bytes: $bytes,
                sha256: $sha,
            }
        };
    }
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => engine!(
            "llama-b13001-bin-macos-arm64.tar.gz",
            17_079_039,
            "d2b4d9f8e07ed9580f3793102ceee9fda43a324dbfb5784f5280c0ae1230a478"
        ),
        ("macos", "x86_64") => engine!(
            "llama-b13001-bin-macos-x64.tar.gz",
            12_796_775,
            "3d99e1ac93ade3eb2b00c3a70e6798f2fdb044890cc9dd16f5afd7d9bea7a16d"
        ),
        ("linux", "x86_64") => engine!(
            "llama-b13001-bin-ubuntu-x64.tar.gz",
            23_788_065,
            "8030e9f4111158b5cdf7e02796689f2376258e6e6f0a63314f7b635ff98f1729"
        ),
        ("linux", "aarch64") => engine!(
            "llama-b13001-bin-ubuntu-arm64.tar.gz",
            19_331_416,
            "21bd669105f0cb0c700b6538b0bf4e16a6e1b11d0836d2ee32108d8a313be809"
        ),
        ("windows", "x86_64") => engine!(
            "llama-b13001-bin-win-cpu-x64.zip",
            25_611_376,
            "c4d922c235249ff53ff3fd9d251b59c066d0b4a9d34dbabb49eb10ecb077025f"
        ),
        ("windows", "aarch64") => engine!(
            "llama-b13001-bin-win-cpu-arm64.zip",
            13_545_531,
            "da3354e45e820f0260a904ceb8fa4af6a7e20e1c40e9c9a3ff275cd5f0a8cb6e"
        ),
        _ => return None,
    })
}

/// A model Opal can download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltInModel {
    /// Its id in settings.
    pub id: &'static str,
    /// Its name, as people know it.
    pub name: &'static str,
    /// The file it is saved as.
    pub file: &'static str,
    /// Where it comes from.
    pub download: Download,
    /// Sizes of other published copies of the same model, so a copy
    /// someone already has is recognised.
    pub other_copies: &'static [u64],
}

/// Phi-4-mini (Microsoft, MIT), 4-bit (`Q4_K_M`), from unsloth's copy at a
/// fixed revision.
pub const PHI_4_MINI: BuiltInModel = BuiltInModel {
    id: "phi-4-mini",
    name: "Phi-4-mini",
    file: "Phi-4-mini-instruct-Q4_K_M.gguf",
    download: Download {
        url: "https://huggingface.co/unsloth/Phi-4-mini-instruct-GGUF/resolve/78eb92a46fc37e6b524df991ed9aca9bc6aa7b80/Phi-4-mini-instruct-Q4_K_M.gguf",
        bytes: 2_491_874_272,
        sha256: "88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a",
    },
    // LM Studio's and bartowski's Q4_K_M copies.
    other_copies: &[2_491_874_400, 2_491_874_688],
};

/// Every built-in model; the first is the default.
pub const MODELS: &[BuiltInModel] = &[PHI_4_MINI];
