//! Developer toolchains and their caches. They live in the home folder
//! without any package record, so they're known by their standard
//! locations; they are reported as tools, never as leftovers.

use std::path::{Path, PathBuf};

pub struct Toolchain {
    pub name: &'static str,
    /// Home-relative folders it owns.
    pub dirs: &'static [&'static str],
    /// The program whose presence means the cleanup command can run.
    pub program: Option<&'static str>,
    /// Its own command for clearing what can be re-downloaded.
    pub cleanup: Option<&'static str>,
}

pub const TOOLCHAINS: &[Toolchain] = &[
    Toolchain { name: "npm", dirs: &[".npm"], program: Some("npm"), cleanup: Some("npm cache clean --force") },
    Toolchain { name: "nvm (Node.js versions)", dirs: &[".nvm"], program: None, cleanup: None },
    Toolchain { name: "pnpm", dirs: &[".local/share/pnpm", ".cache/pnpm", ".local/state/pnpm"], program: Some("pnpm"), cleanup: Some("pnpm store prune") },
    Toolchain { name: "Yarn", dirs: &[".yarn", ".cache/yarn"], program: Some("yarn"), cleanup: Some("yarn cache clean") },
    Toolchain { name: "Bun", dirs: &[".bun"], program: Some("bun"), cleanup: Some("bun pm cache rm") },
    Toolchain { name: "Deno", dirs: &[".deno", ".cache/deno"], program: None, cleanup: None },
    Toolchain { name: "node-gyp", dirs: &[".cache/node-gyp"], program: None, cleanup: None },
    Toolchain { name: "Rust (rustup)", dirs: &[".rustup"], program: None, cleanup: None },
    Toolchain { name: "Cargo", dirs: &[".cargo"], program: None, cleanup: None },
    Toolchain { name: "Go", dirs: &["go", ".cache/go-build"], program: Some("go"), cleanup: Some("go clean -cache -modcache") },
    Toolchain { name: "pip", dirs: &[".cache/pip"], program: Some("pip3"), cleanup: Some("pip3 cache purge") },
    Toolchain { name: "pipx", dirs: &[".local/share/pipx", ".local/state/pipx", ".cache/pipx"], program: None, cleanup: None },
    Toolchain { name: "uv", dirs: &[".local/share/uv", ".cache/uv"], program: Some("uv"), cleanup: Some("uv cache clean") },
    Toolchain { name: "pyenv", dirs: &[".pyenv"], program: None, cleanup: None },
    Toolchain { name: "Conda", dirs: &["miniconda3", "anaconda3", "miniforge3", ".conda"], program: Some("conda"), cleanup: Some("conda clean --all") },
    Toolchain { name: "Jedi (Python)", dirs: &[".cache/jedi"], program: None, cleanup: None },
    Toolchain { name: "Hugging Face models", dirs: &[".cache/huggingface"], program: None, cleanup: None },
    Toolchain { name: "Maven", dirs: &[".m2"], program: None, cleanup: None },
    Toolchain { name: "Gradle", dirs: &[".gradle"], program: None, cleanup: None },
    Toolchain { name: "Kotlin", dirs: &[".local/share/kotlin", ".cache/main.kts.compiled.cache"], program: None, cleanup: None },
    Toolchain { name: "JNA", dirs: &[".cache/JNA"], program: None, cleanup: None },
    Toolchain { name: "SDKMAN!", dirs: &[".sdkman"], program: None, cleanup: None },
    Toolchain { name: ".NET", dirs: &[".dotnet", ".nuget"], program: None, cleanup: None },
    Toolchain { name: "Composer (PHP)", dirs: &[".config/composer", ".cache/composer"], program: Some("composer"), cleanup: Some("composer clear-cache") },
    Toolchain { name: "Playwright browsers", dirs: &[".cache/ms-playwright", ".cache/ms-playwright-go", ".cache/ms-playwright-mcp"], program: None, cleanup: None },
    Toolchain { name: "Puppeteer browsers", dirs: &[".cache/puppeteer"], program: None, cleanup: None },
    Toolchain { name: "Electron downloads", dirs: &[".cache/electron", ".cache/electron-builder"], program: None, cleanup: None },
    Toolchain { name: "Prisma engines", dirs: &[".cache/prisma", ".cache/prisma-nodejs"], program: None, cleanup: None },
    Toolchain { name: "TypeScript", dirs: &[".cache/typescript"], program: None, cleanup: None },
    Toolchain { name: "Android SDK", dirs: &["Android/Sdk", ".android"], program: None, cleanup: None },
    Toolchain { name: "Flutter", dirs: &[".pub-cache", "flutter"], program: None, cleanup: None },
    Toolchain { name: "Docker", dirs: &[".docker"], program: None, cleanup: None },
];

/// A toolchain's folders that exist under `home`.
pub fn present(home: &Path, toolchain: &Toolchain) -> Vec<PathBuf> {
    toolchain
        .dirs
        .iter()
        .map(|d| home.join(d))
        .filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()))
        .collect()
}
