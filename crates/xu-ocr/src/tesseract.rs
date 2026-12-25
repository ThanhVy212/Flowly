//! Optional Tesseract OCR pack.
//!
//! Windows does not ship a Vietnamese OCR language pack, so the built-in
//! [`Windows.Media.Ocr`](crate::read_receipt) engine falls back to `en-US` and
//! loses diacritics. Users who need exact Vietnamese text can install
//! [Tesseract](https://github.com/tesseract-ocr/tesseract) with `vie`:
//!
//! * a normal Tesseract installation (Program Files / PATH) is detected
//!   automatically, or
//! * the Settings screen has one **Install** button that downloads the pinned
//!   official Windows installer of Tesseract, verifies its size/SHA-256,
//!   extracts its portable runtime with a pinned 7-Zip helper (no admin rights,
//!   no installer execution) into `%APPDATA%\xu\ocr\tesseract`, and adds
//!   pinned `vie`/`eng` data from `tessdata_fast`. It only ever touches the
//!   network when the user clicks that button (or runs `xu ocr --install`).
//!
//! The engine is only used when `vie` is actually available; otherwise the app
//! keeps using Windows OCR.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Sub-folder of the app data directory that holds an app-managed pack.
const PACK_DIR: &str = "tesseract";
/// Metadata written inside an app-managed pack after a successful install.
const PACK_MANIFEST: &str = "flowly-pack.json";
/// Refuse absurd packs/archives (a full Tesseract install is ~80 MB).
const MAX_PACK_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PACK_ENTRIES: usize = 5_000;

/// Pinned official Tesseract Windows installer (GitHub release `5.5.6`).
const TESSERACT_VERSION: &str = "5.5.6";
const TESSERACT_BUILD: &str = "5.5.6.20261219";
const TESSERACT_ASSET: &str = "tesseract-ocr-w64-setup-5.5.6.20261219.exe";
const TESSERACT_URL: &str = "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe";
const TESSERACT_SIZE: u64 = 20_531_742;
const TESSERACT_SHA256: &str = "094084a2c183be3b2d834ae5e15a942ebb85695ea164b1364e50d650c931d7e8";

/// Pinned `tesseract-ocr/tessdata_fast` commit (`main` on 2024-08-01).
const TESSDATA_SOURCE: &str = "tesseract-ocr/tessdata_fast";

/// Pinned official 7-Zip 26.06 helpers used only to extract the NSIS
/// installer without running it (so no elevation/UAC or registry changes).
/// They are verified, run hidden from a temporary folder and deleted after.
const SEVENZIP_VERSION: &str = "26.06";
const SEVENZIP_STANDALONE: PinnedFile = PinnedFile {
    file_name: "7zr.exe",
    url: "https://github.com/ip7z/7zip/releases/download/26.06/7zr.exe",
    byte_size: 600_064,
    sha256: "e80db2dad715a6c5adabe292d31ed54e11f4e9b99ca349827b50573b175891bc",
};
const SEVENZIP_BUNDLE: PinnedFile = PinnedFile {
    file_name: "7z2606-x64.exe",
    url: "https://github.com/ip7z/7zip/releases/download/26.06/7z2606-x64.exe",
    byte_size: 1_659_704,
    sha256: "9b697f65ecc2d9b0152f5ee96d72dde522a7827690349d9307935dacf40f42ec",
};

struct PinnedFile {
    file_name: &'static str,
    url: &'static str,
    byte_size: u64,
    sha256: &'static str,
}

const INSTALLER: PinnedFile = PinnedFile {
    file_name: TESSERACT_ASSET,
    url: TESSERACT_URL,
    byte_size: TESSERACT_SIZE,
    sha256: TESSERACT_SHA256,
};

const LANG_FILES: &[PinnedFile] = &[
    PinnedFile {
        file_name: "vie.traineddata",
        url: "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/87416418657359cb625c412a48b6e1d6d41c29bd/vie.traineddata",
        byte_size: 531_275,
        sha256: "79df64caf7bcfb2a27df5042ecb6121e196eada34da774956995747636d5bfa1",
    },
    PinnedFile {
        file_name: "eng.traineddata",
        url: "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/87416418657359cb625c412a48b6e1d6d41c29bd/eng.traineddata",
        byte_size: 4_113_088,
        sha256: "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2",
    },
];

/// Progress sent to the UI while the one-click installer runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    /// `download_tesseract`, `install_tesseract`, `download_vie`,
    /// `download_eng`, `verify`, `done`.
    pub stage: String,
    pub message: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

/// Static metadata about the pinned one-click OCR install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoInstallInfo {
    pub package_name: String,
    pub version: String,
    pub license: String,
    pub source: String,
    pub source_url: String,
    pub approx_download_bytes: u64,
    pub languages: Vec<String>,
}

/// Metadata Flowly writes inside an app-managed pack after a successful
/// install so the Settings screen can show where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPack {
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub catalog_id: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

/// Status of one Tesseract installation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TesseractStatus {
    /// Folder that contains `tesseract.exe`.
    pub dir: String,
    pub exe: String,
    pub version: String,
    /// Traineddata languages, e.g. `eng`, `vie`.
    pub languages: Vec<String>,
    /// `managed` (installed into the app data folder), `env`
    /// (`XU_TESSERACT_DIR`), `system` (Program Files) or `path`.
    pub source: String,
    /// Whether the pack can read Vietnamese diacritics.
    pub has_vietnamese: bool,
}

/// What the OCR screen needs to explain the current setup.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrStatus {
    /// OCR languages of the built-in `Windows.Media.Ocr` engine.
    pub windows_languages: Vec<String>,
    /// First usable Tesseract install, even when it lacks Vietnamese.
    pub tesseract: Option<TesseractStatus>,
    /// `tesseract` when a Vietnamese-capable pack is active, else `windows`.
    pub active: String,
    /// Human-readable engine label for the Add form, e.g. `vi-VN (Tesseract)`.
    pub active_language: Option<String>,
    /// Folder of an app-managed pack (for the "remove" button).
    pub pack_dir: Option<String>,
    /// True when the active Tesseract comes from an app-managed pack.
    pub pack_managed: bool,
    /// Metadata of the installed app-managed pack, when known.
    pub installed_pack: Option<InstalledPack>,
    /// What the one-click installer will download and install.
    pub install_info: AutoInstallInfo,
}

impl Default for AutoInstallInfo {
    fn default() -> Self {
        auto_install_info()
    }
}

#[derive(Debug, Clone)]
pub struct Engine {
    dir: PathBuf,
    exe: PathBuf,
    tessdata: Option<PathBuf>,
    version: String,
    languages: Vec<String>,
    source: &'static str,
}

impl Engine {
    pub fn has_vietnamese(&self) -> bool {
        self.languages
            .iter()
            .any(|lang| lang.eq_ignore_ascii_case("vie"))
    }

    fn language_arg(&self) -> String {
        let has = |tag: &str| {
            self.languages
                .iter()
                .any(|lang| lang.eq_ignore_ascii_case(tag))
        };
        match (has("vie"), has("eng")) {
            (true, true) => "vie+eng".to_string(),
            (true, false) => "vie".to_string(),
            (false, true) => "eng".to_string(),
            (false, false) => self
                .languages
                .first()
                .cloned()
                .unwrap_or_else(|| "eng".to_string()),
        }
    }

    pub(crate) fn language_label(&self) -> String {
        if self.has_vietnamese() {
            "vi-VN (Tesseract)".to_string()
        } else {
            "en-US (Tesseract)".to_string()
        }
    }

    fn status(&self) -> TesseractStatus {
        TesseractStatus {
            dir: self.dir.display().to_string(),
            exe: self.exe.display().to_string(),
            version: self.version.clone(),
            languages: self.languages.clone(),
            source: self.source.to_string(),
            has_vietnamese: self.has_vietnamese(),
        }
    }
}

/// App data folder for the optional pack: `%APPDATA%\xu\ocr`.
pub fn pack_root() -> Result<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| anyhow!("không xác định được thư mục dữ liệu"))?;
    Ok(base.join("xu").join("ocr"))
}

/// Folder of an app-managed pack: `%APPDATA%\xu\ocr\tesseract`.
pub fn managed_dir() -> Result<PathBuf> {
    Ok(pack_root()?.join(PACK_DIR))
}

fn total_download_bytes() -> u64 {
    [&SEVENZIP_STANDALONE, &SEVENZIP_BUNDLE, &INSTALLER]
        .into_iter()
        .map(|file| file.byte_size)
        .sum::<u64>()
        + LANG_FILES.iter().map(|file| file.byte_size).sum::<u64>()
}

/// Catalog of what the single Install button downloads (pinned URLs/hashes).
pub fn auto_install_info() -> AutoInstallInfo {
    AutoInstallInfo {
        package_name: format!("Tesseract {TESSERACT_VERSION} + vie/eng (tessdata_fast)"),
        version: TESSERACT_BUILD.to_string(),
        license: "Apache-2.0".to_string(),
        source: format!("tesseract-ocr/tesseract + {TESSDATA_SOURCE}"),
        source_url: "https://github.com/tesseract-ocr/tesseract/releases/tag/5.5.6".to_string(),
        approx_download_bytes: total_download_bytes(),
        languages: vec!["vie".to_string(), "eng".to_string()],
    }
}

fn write_installed_pack(dir: &Path, pack: &InstalledPack) -> Result<()> {
    let text = serde_json::to_string_pretty(pack).context("không tạo được thông tin gói OCR")?;
    fs::write(dir.join(PACK_MANIFEST), text).context("không ghi được thông tin gói OCR")?;
    Ok(())
}

fn read_installed_pack(dir: &Path) -> Option<InstalledPack> {
    let text = fs::read_to_string(dir.join(PACK_MANIFEST)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Every Tesseract installation we can find, in priority order.
pub fn discover() -> Vec<Engine> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Ok(dir) = std::env::var("XU_TESSERACT_DIR") {
        if !dir.trim().is_empty() {
            candidates.push((PathBuf::from(dir.trim()), "env"));
        }
    }
    if let Ok(dir) = managed_dir() {
        candidates.push((dir, "managed"));
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(var) {
            if !base.trim().is_empty() {
                candidates.push((Path::new(base.trim()).join("Tesseract-OCR"), "system"));
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            candidates.push((
                Path::new(local.trim())
                    .join("Programs")
                    .join("Tesseract-OCR"),
                "system",
            ));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if dir.join("tesseract.exe").is_file() {
                candidates.push((dir, "path"));
                break;
            }
        }
    }

    let mut seen = Vec::new();
    let mut engines = Vec::new();
    for (dir, source) in candidates {
        let key = dir.to_string_lossy().to_ascii_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        if let Some(engine) = probe(&dir, source) {
            engines.push(engine);
        }
    }
    engines
}

/// First installation that can read Vietnamese, if any.
pub fn active() -> Option<Engine> {
    discover().into_iter().find(Engine::has_vietnamese)
}

fn probe(dir: &Path, source: &'static str) -> Option<Engine> {
    let exe = dir.join("tesseract.exe");
    if !exe.is_file() {
        return None;
    }
    let tessdata = dir.join("tessdata");
    let tessdata = tessdata.is_dir().then_some(tessdata);
    let languages = list_languages(&exe, tessdata.as_deref())?;
    if languages.is_empty() {
        return None;
    }
    let version = version_of(&exe).unwrap_or_else(|| "Tesseract".to_string());
    Some(Engine {
        dir: dir.to_path_buf(),
        exe,
        tessdata,
        version,
        languages,
        source,
    })
}

fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn base_command(exe: &Path, tessdata: Option<&Path>) -> Command {
    let mut cmd = Command::new(exe);
    if let Some(dir) = tessdata {
        cmd.arg("--tessdata-dir").arg(dir);
    }
    // Never flash a console window when the GUI shells out.
    hide_window(&mut cmd);
    cmd
}

fn version_of(exe: &Path) -> Option<String> {
    let output = base_command(exe, None).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
}

fn list_languages(exe: &Path, tessdata: Option<&Path>) -> Option<Vec<String>> {
    let output = base_command(exe, tessdata)
        .arg("--list-langs")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut languages: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| !line.starts_with("List of available"))
        .filter(|line| !line.contains(':'))
        .map(|line| line.trim_end_matches('*').to_string())
        .filter(|line| {
            !line.is_empty()
                && line
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        })
        .collect();
    languages.sort();
    languages.dedup();
    Some(languages)
}

/// OCR an image with Tesseract across several preprocessed passes.
///
/// One raw Tesseract pass (`--psm 6` on the original photo) reads poorly on
/// real receipts: tiny thermal text, symptoms like a skewed photo or coloured
/// paper, and table columns need different zoom/contrast/PSM variants. This
/// builds the same upscaled colour/contrast/min-channel passes used by the
/// Windows backend and fuses their text in [`crate::fuse_receipt_texts`].
///
/// The images are written as temporary PNGs so WebP receipts work even when
/// Leptonica was built without WebP support.
pub fn recognize_passes(engine: &Engine, image_path: &Path) -> Result<Vec<String>> {
    let original = image::open(image_path)
        .with_context(|| format!("không đọc được ảnh: {}", image_path.display()))?;
    let temp = tempfile::Builder::new()
        .prefix("flowly-ocr-")
        .tempdir()
        .context("không tạo được thư mục tạm cho OCR")?;

    let (color_1200, _, _) = crate::preprocess::prepare_image(&original, 1200);
    let (color_2000, _, _) = crate::preprocess::prepare_image(&original, 2000);
    let (enhanced, _, _) = crate::preprocess::prepare_enhanced(&original, false);
    let (enhanced_clean, _, _) = crate::preprocess::prepare_enhanced(&original, true);
    let (min_channel, _, _) = crate::preprocess::prepare_min(&original);

    // PSM 4 (single column of variable-size text) reads receipt tables and
    // e-invoice forms best; PSM 6 (uniform block) recovers numbered rows and
    // totals that PSM 4 splits apart (e.g. `Giờ vào`/`Giờ ra` merging lines).
    let passes: [(&str, &image::DynamicImage, &str); 6] = [
        ("p1200-psm4", &color_1200, "4"),
        ("p1200-psm6", &color_1200, "6"),
        ("p2000-psm4", &color_2000, "4"),
        ("enhanced-psm4", &enhanced, "4"),
        ("enhanced-clean-psm4", &enhanced_clean, "4"),
        ("min-psm4", &min_channel, "4"),
    ];
    let language = engine.language_arg();
    let mut texts = Vec::with_capacity(passes.len());
    let mut errors = Vec::new();
    for (index, (name, image, psm)) in passes.into_iter().enumerate() {
        let png = temp.path().join(format!("{index}-{name}.png"));
        image
            .save_with_format(&png, image::ImageFormat::Png)
            .with_context(|| format!("không ghi được file tạm cho OCR ({name})"))?;
        match run_tesseract(engine, &png, psm, &language) {
            Ok(text) if !text.trim().is_empty() => texts.push(text),
            Ok(_) => {}
            Err(error) => errors.push(format!("{name}: {error:#}")),
        }
    }
    if texts.is_empty() {
        bail!(
            "Tesseract không đọc được ảnh{}",
            if errors.is_empty() {
                String::new()
            } else {
                format!(": {}", errors.join("; "))
            }
        );
    }
    Ok(texts)
}

fn run_tesseract(engine: &Engine, image: &Path, psm: &str, language: &str) -> Result<String> {
    let output = base_command(&engine.exe, engine.tessdata.as_deref())
        .arg(image)
        .arg("stdout")
        .args(["--psm", psm, "-l", language, "--dpi", "300"])
        .output()
        .with_context(|| format!("không chạy được {}", engine.exe.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        bail!(
            "Tesseract trả lỗi{}{}",
            if detail.is_empty() { "" } else { ": " },
            detail
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"))
}

/// Snapshot used by the Settings screen and `xu ocr --languages`.
pub fn status() -> OcrStatus {
    let windows_languages = crate::available_languages().unwrap_or_default();
    let engines = discover();
    let active = engines.iter().find(|engine| engine.has_vietnamese());
    let shown = active.or_else(|| engines.first());
    let tesseract = shown.map(Engine::status);
    let active_language = match active {
        Some(engine) => Some(engine.language_label()),
        None => windows_languages
            .iter()
            .find(|tag| tag.to_ascii_lowercase().starts_with("vi"))
            .cloned()
            .or_else(|| {
                windows_languages
                    .iter()
                    .find(|tag| tag.eq_ignore_ascii_case("en-US"))
                    .cloned()
            })
            .or_else(|| windows_languages.first().cloned()),
    };
    let pack_dir = managed_dir().ok().filter(|dir| dir.is_dir());
    let installed_pack = managed_dir().ok().and_then(|dir| read_installed_pack(&dir));
    OcrStatus {
        windows_languages,
        tesseract,
        active: if active.is_some() {
            "tesseract"
        } else {
            "windows"
        }
        .to_string(),
        active_language,
        pack_dir: pack_dir.map(|dir| dir.display().to_string()),
        pack_managed: active
            .map(|engine| engine.source == "managed")
            .unwrap_or(false),
        installed_pack,
        install_info: auto_install_info(),
    }
}

// ---------------------------------------------------------------------------
// One-click auto install (pinned HTTPS downloads)
// ---------------------------------------------------------------------------

/// Download the pinned installer + language data and install the app-managed
/// pack into `%APPDATA%\xu\ocr\tesseract`.
pub fn auto_install() -> Result<OcrStatus> {
    auto_install_with(|_| {})?;
    Ok(status())
}

/// Like [`auto_install`], reporting progress to `progress`.
///
/// Every download is HTTPS-only and verified against a pinned byte size and
/// SHA-256 before it is used or kept. The official NSIS installer is never
/// executed: the pinned 7-Zip helpers extract its files into a temporary
/// folder, only the portable runtime (exe, DLLs, configs, license docs) is
/// copied, and pinned `vie`/`eng` data is added. An existing working pack is
/// only replaced after the new pack runs and reports `vie`.
pub fn auto_install_with<F>(mut progress: F) -> Result<()>
where
    F: FnMut(InstallProgress),
{
    let root = pack_root()?;
    fs::create_dir_all(&root).context("không tạo được thư mục OCR")?;
    let total = total_download_bytes();
    let downloads = tempfile::Builder::new()
        .prefix("flowly-ocr-dl-")
        .tempdir_in(&root)
        .context("không tạo được thư mục tải OCR tạm")?;
    let setup = tempfile::Builder::new()
        .prefix("flowly-ocr-setup-")
        .tempdir_in(&root)
        .context("không tạo được thư mục giải nén OCR tạm")?;
    let setup_dir = setup.path().to_path_buf();
    let mut downloaded: u64 = 0;

    let result = (|| -> Result<()> {
        let extractor_message = format!("Đang tải công cụ giải nén 7-Zip {SEVENZIP_VERSION}…");
        report(
            &mut progress,
            "download_extractor",
            &extractor_message,
            downloaded,
            total,
        );
        let standalone = downloads.path().join(SEVENZIP_STANDALONE.file_name);
        download_pinned(
            &SEVENZIP_STANDALONE,
            &standalone,
            "download_extractor",
            &extractor_message,
            downloaded,
            total,
            &mut progress,
        )?;
        downloaded += SEVENZIP_STANDALONE.byte_size;

        let bundle = downloads.path().join(SEVENZIP_BUNDLE.file_name);
        download_pinned(
            &SEVENZIP_BUNDLE,
            &bundle,
            "download_extractor",
            &extractor_message,
            downloaded,
            total,
            &mut progress,
        )?;
        downloaded += SEVENZIP_BUNDLE.byte_size;

        let installer_message = format!("Đang tải Tesseract {TESSERACT_VERSION}…");
        report(
            &mut progress,
            "download_tesseract",
            &installer_message,
            downloaded,
            total,
        );
        let installer = downloads.path().join(INSTALLER.file_name);
        download_pinned(
            &INSTALLER,
            &installer,
            "download_tesseract",
            &installer_message,
            downloaded,
            total,
            &mut progress,
        )?;
        downloaded += INSTALLER.byte_size;

        report(
            &mut progress,
            "extract_tesseract",
            "Đang giải nén Tesseract…",
            downloaded,
            total,
        );
        let tools_dir = downloads.path().join("tools");
        fs::create_dir_all(&tools_dir).context("không tạo được thư mục công cụ giải nén")?;
        extract_with_7zip(&standalone, &bundle, &tools_dir)?;
        let sevenzip = tools_dir.join("7z.exe");
        if !sevenzip.is_file() || !tools_dir.join("7z.dll").is_file() {
            bail!("không giải nén được công cụ 7-Zip");
        }
        extract_with_7zip(&sevenzip, &installer, &setup_dir)?;
        if !setup_dir.join("tesseract.exe").is_file() {
            bail!("bộ cài Tesseract không chứa tesseract.exe");
        }

        let staging = root.join(format!("tesseract.new-{}", std::process::id()));
        if staging.exists() {
            let _ = fs::remove_dir_all(&staging);
        }
        let pack_result = (|| -> Result<()> {
            fs::create_dir_all(staging.join("tessdata"))
                .context("không tạo được thư mục gói OCR tạm")?;
            copy_portable_runtime(&setup_dir, &staging)?;

            for file in LANG_FILES {
                let lang = file.file_name.trim_end_matches(".traineddata");
                let stage = format!("download_{lang}");
                let message = format!("Đang tải dữ liệu {lang}…");
                let dest = staging.join("tessdata").join(file.file_name);
                report(&mut progress, &stage, &message, downloaded, total);
                download_pinned(
                    file,
                    &dest,
                    &stage,
                    &message,
                    downloaded,
                    total,
                    &mut progress,
                )?;
                downloaded += file.byte_size;
            }

            report(
                &mut progress,
                "verify",
                "Đang kiểm tra Tesseract và dữ liệu tiếng Việt…",
                downloaded,
                total,
            );
            let engine = probe(&staging, "managed").ok_or_else(|| {
                anyhow!("Tesseract vừa cài không chạy được (thiếu DLL hoặc tesseract.exe)")
            })?;
            if !engine.has_vietnamese() {
                bail!("thiếu tessdata/vie.traineddata sau khi cài");
            }
            let manifest = InstalledPack {
                name: format!("Tesseract {TESSERACT_VERSION} + vie/eng (tessdata_fast)"),
                version: Some(TESSERACT_BUILD.to_string()),
                catalog_id: Some("tesseract-vie-fast".to_string()),
                license: Some("Apache-2.0".to_string()),
                source: Some(format!("tesseract-ocr/tesseract + {TESSDATA_SOURCE}")),
            };
            write_installed_pack(&staging, &manifest)?;
            swap_pack(&staging, &root.join(PACK_DIR))?;
            Ok(())
        })();
        if pack_result.is_err() && staging.exists() {
            let _ = fs::remove_dir_all(&staging);
        }
        pack_result
    })();

    drop(setup);
    drop(downloads);
    result?;

    report(
        &mut progress,
        "done",
        "Đã cài OCR tiếng Việt.",
        total,
        total,
    );
    Ok(())
}

fn report<F: FnMut(InstallProgress)>(
    progress: &mut F,
    stage: &str,
    message: &str,
    downloaded_bytes: u64,
    total_bytes: u64,
) {
    progress(InstallProgress {
        stage: stage.to_string(),
        message: message.to_string(),
        downloaded_bytes,
        total_bytes,
    });
}

fn curl_exe() -> PathBuf {
    if let Ok(root) = std::env::var("SystemRoot") {
        let candidate = Path::new(root.trim()).join("System32").join("curl.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("curl.exe")
}

fn download_pinned<F: FnMut(InstallProgress)>(
    file: &PinnedFile,
    dest: &Path,
    stage: &str,
    message: &str,
    base: u64,
    total: u64,
    progress: &mut F,
) -> Result<()> {
    if !file.url.starts_with("https://") {
        bail!("địa chỉ tải OCR phải dùng HTTPS: {}", file.url);
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).context("không tạo được thư mục tải OCR")?;
    }
    let mut cmd = Command::new(curl_exe());
    cmd.args([
        "--location",
        "--fail",
        "--silent",
        "--show-error",
        "--retry",
        "2",
        "--retry-delay",
        "1",
        "--connect-timeout",
        "20",
        "--max-time",
        "300",
        "-A",
        "Flowly/0.1",
        "-o",
    ])
    .arg(dest)
    .arg(file.url)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    hide_window(&mut cmd);
    let mut child = cmd.spawn().with_context(|| {
        "không chạy được curl.exe để tải OCR (cần Windows 10 1803 trở lên)".to_string()
    })?;
    let started = Instant::now();
    let mut last_report = Instant::now();
    loop {
        if let Some(status) = child
            .try_wait()
            .context("không theo dõi được tiến trình tải OCR")?
        {
            if !status.success() {
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    let _ = pipe.read_to_string(&mut stderr);
                }
                let _ = fs::remove_file(dest);
                let detail = stderr.trim();
                bail!(
                    "tải {} thất bại{}{}",
                    file.file_name,
                    if detail.is_empty() { "" } else { ": " },
                    detail
                );
            }
            break;
        }
        if started.elapsed() > Duration::from_secs(330) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(dest);
            bail!("tải {} quá lâu (quá 5 phút)", file.file_name);
        }
        if last_report.elapsed() >= Duration::from_millis(120) {
            let current = fs::metadata(dest).map(|meta| meta.len()).unwrap_or(0);
            let shown = base.saturating_add(current.min(file.byte_size)).min(total);
            report(progress, stage, message, shown, total);
            last_report = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    if let Err(error) = verify_pinned(dest, file) {
        let _ = fs::remove_file(dest);
        return Err(error);
    }
    report(
        progress,
        stage,
        message,
        base.saturating_add(file.byte_size).min(total),
        total,
    );
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        fs::File::open(path).with_context(|| format!("không mở được {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(to_hex(hasher.finalize().as_slice()))
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn verify_pinned(path: &Path, file: &PinnedFile) -> Result<()> {
    let bytes = fs::metadata(path)
        .with_context(|| format!("không thấy file {}", file.file_name))?
        .len();
    if bytes != file.byte_size {
        bail!(
            "file {} sai kích thước ({} byte, cần {} byte)",
            file.file_name,
            bytes,
            file.byte_size
        );
    }
    let actual = sha256_file(path)?;
    if !actual.eq_ignore_ascii_case(file.sha256) {
        bail!(
            "mã kiểm tra SHA-256 của {} không khớp (file có thể bị lỗi hoặc bị thay thế)",
            file.file_name
        );
    }
    Ok(())
}

/// Run a pinned 7-Zip binary (`7zr.exe` or `7z.exe`) hidden to extract
/// `archive` into `out_dir`. The archive and binaries are already verified
/// against their pinned SHA-256; nothing is installed or registered.
fn extract_with_7zip(extractor: &Path, archive: &Path, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)
        .with_context(|| format!("không tạo được thư mục {}", out_dir.display()))?;
    let mut cmd = Command::new(extractor);
    cmd.arg("x")
        .arg(archive)
        // Relative `-o.` with cwd = out_dir avoids quoting issues with spaces.
        .arg("-o.")
        .arg("-y")
        .current_dir(out_dir);
    hide_window(&mut cmd);
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .with_context(|| format!("không chạy được {}", extractor.display()))?;
    let started = Instant::now();
    loop {
        if let Some(status) = child
            .try_wait()
            .with_context(|| format!("không theo dõi được {}", extractor.display()))?
        {
            if !status.success() {
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    let _ = pipe.read_to_string(&mut stderr);
                }
                let detail = stderr.trim();
                bail!(
                    "không giải nén được {} (mã {}){}",
                    archive
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| archive.display().to_string()),
                    status.code().unwrap_or(-1),
                    if detail.is_empty() {
                        String::new()
                    } else {
                        // Keep only the last line so an error dialog stays short.
                        format!(": {}", detail.lines().last().unwrap_or(detail))
                    }
                );
            }
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("giải nén {} quá lâu", archive.display());
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)
        .with_context(|| format!("không tạo được thư mục {}", dest.display()))?;
    let entries = fs::read_dir(src).with_context(|| format!("không đọc được {}", src.display()))?;
    for entry in entries {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = dest.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target).with_context(|| {
                format!(
                    "không chép được {} sang {}",
                    entry.path().display(),
                    target.display()
                )
            })?;
        }
    }
    Ok(())
}

/// Copy only the portable runtime (exe, DLLs, configs, license docs) out of
/// the temporary NSIS installation. Language data comes from our pinned files.
fn copy_portable_runtime(setup_dir: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest.join("tessdata")).context("không tạo được thư mục gói OCR")?;
    let entries = fs::read_dir(setup_dir)
        .with_context(|| format!("không đọc được thư mục cài tạm {}", setup_dir.display()))?;
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if lower == "tesseract.exe" || lower.ends_with(".dll") {
            fs::copy(entry.path(), dest.join(&name))
                .with_context(|| format!("không chép được {}", entry.path().display()))?;
        }
    }
    for sub in ["doc", "tessdata/configs", "tessdata/tessconfigs"] {
        let src = setup_dir.join(sub);
        if src.is_dir() {
            copy_dir_recursive(&src, &dest.join(sub))?;
        }
    }
    let pdf_ttf = setup_dir.join("tessdata").join("pdf.ttf");
    if pdf_ttf.is_file() {
        fs::copy(&pdf_ttf, dest.join("tessdata").join("pdf.ttf"))
            .context("không chép được pdf.ttf")?;
    }
    Ok(())
}

fn swap_pack(staging: &Path, dest: &Path) -> Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| anyhow!("đường dẫn gói OCR không hợp lệ"))?;
    let backup = parent.join(format!("tesseract.old-{}", std::process::id()));
    if backup.exists() {
        let _ = fs::remove_dir_all(&backup);
    }
    let had_old = dest.exists();
    if had_old {
        fs::rename(dest, &backup).context("không tạm chuyển được gói OCR cũ")?;
    }
    match fs::rename(staging, dest) {
        Ok(()) => {
            if had_old {
                let _ = fs::remove_dir_all(&backup);
            }
            Ok(())
        }
        Err(error) => {
            if had_old {
                let _ = fs::rename(&backup, dest);
            }
            Err(error).context("không chuyển được gói OCR vào thư mục dữ liệu")
        }
    }
}

// ---------------------------------------------------------------------------
// Optional zip pack (kept for CLI/offline installs; not shown in the UI)
// ---------------------------------------------------------------------------

/// Install a pack from a `.zip` into `%APPDATA%\xu\ocr\tesseract`.
///
/// The zip must contain `tesseract.exe` and `tessdata/vie.traineddata`
/// (optionally inside one top-level folder, e.g. `Tesseract-OCR/`). The pack is
/// extracted to a staging folder, validated by actually running it, and only
/// then swapped in, so a broken archive never replaces a working pack.
pub fn install_from_zip(zip_path: &Path) -> Result<OcrStatus> {
    install_from_zip_at(zip_path, &pack_root()?)?;
    Ok(status())
}

fn install_from_zip_at(zip_path: &Path, root: &Path) -> Result<()> {
    let zip_name = zip_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| zip_path.display().to_string());
    let recorded_pack = InstalledPack {
        name: zip_name,
        version: None,
        catalog_id: None,
        license: None,
        source: None,
    };
    fs::create_dir_all(root).context("không tạo được thư mục OCR")?;
    let staging = root.join(format!("tesseract.new-{}", std::process::id()));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    let result = (|| -> Result<()> {
        extract_pack(zip_path, &staging)?;
        let engine = probe(&staging, "managed")
            .ok_or_else(|| anyhow!("gói OCR không chạy được (thiếu tesseract.exe hoặc DLL)"))?;
        if !engine.has_vietnamese() {
            bail!("gói OCR thiếu tessdata/vie.traineddata nên không đọc được dấu tiếng Việt");
        }
        write_installed_pack(&staging, &recorded_pack)?;
        swap_pack(&staging, &root.join(PACK_DIR))?;
        Ok(())
    })();
    if result.is_err() && staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// Remove the app-managed pack. A system-wide Tesseract installation is left
/// untouched (uninstall it with its own uninstaller).
pub fn remove_pack() -> Result<bool> {
    remove_pack_at(&pack_root()?)
}

fn remove_pack_at(root: &Path) -> Result<bool> {
    let dir = root.join(PACK_DIR);
    if !dir.exists() {
        return Ok(false);
    }
    fs::remove_dir_all(&dir).context("không xoá được gói OCR")?;
    Ok(true)
}

fn normalize_entry(name: &str) -> String {
    name.replace('\\', "/")
}

/// Folder prefix inside the zip that contains `tesseract.exe`, or empty when
/// the files sit at the zip root.
fn pack_prefix(names: &[String]) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for name in names {
        let normalized = normalize_entry(name);
        if normalized.to_ascii_lowercase().ends_with("tesseract.exe") {
            let depth = normalized.matches('/').count();
            let prefix = match normalized.rfind('/') {
                Some(index) => normalized[..=index].to_string(),
                None => String::new(),
            };
            if best
                .as_ref()
                .map(|(best_depth, _)| depth < *best_depth)
                .unwrap_or(true)
            {
                best = Some((depth, prefix));
            }
        }
    }
    best.map(|(_, prefix)| prefix)
}

/// Extract a pack zip into `dest`, stripping the pack's top-level folder.
///
/// Only entries below `tesseract.exe` are extracted; absolute paths and `..`
/// components are rejected, and the total unpacked size is capped.
pub fn extract_pack(zip_path: &Path, dest: &Path) -> Result<()> {
    let file = fs::File::open(zip_path)
        .with_context(|| format!("không mở được file gói OCR: {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("file không phải zip hợp lệ")?;
    if archive.len() > MAX_PACK_ENTRIES {
        bail!("gói OCR có quá nhiều file (>{MAX_PACK_ENTRIES})");
    }

    let mut names = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        names.push(entry.name()?.to_string());
    }
    let prefix = pack_prefix(&names).ok_or_else(|| anyhow!("gói OCR không có tesseract.exe"))?;
    let prefix_lower = prefix.to_ascii_lowercase();
    let has_vietnamese = names.iter().any(|name| {
        let normalized = normalize_entry(name);
        normalized
            .to_ascii_lowercase()
            .eq_ignore_ascii_case(&format!("{prefix_lower}tessdata/vie.traineddata"))
    });
    if !has_vietnamese {
        bail!("gói OCR thiếu tessdata/vie.traineddata");
    }

    fs::create_dir_all(dest)?;
    let mut total: u64 = 0;
    let mut written = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let raw_name = entry.name()?.to_string();
        if entry.enclosed_name().is_none() {
            bail!("gói OCR chứa đường dẫn không an toàn: {raw_name}");
        }
        let normalized = normalize_entry(&raw_name);
        if !normalized.to_ascii_lowercase().starts_with(&prefix_lower) {
            continue;
        }
        let relative = &normalized[prefix.len()..];
        if relative.is_empty() {
            continue;
        }
        let relative_path = Path::new(relative);
        if !relative_path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        {
            bail!("gói OCR chứa đường dẫn không an toàn: {raw_name}");
        }
        let target = dest.join(relative_path);
        if entry.is_dir() || relative.ends_with('/') {
            fs::create_dir_all(&target)?;
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_PACK_BYTES {
            bail!(
                "gói OCR quá lớn (giải nén vượt quá {} MB)",
                MAX_PACK_BYTES / 1024 / 1024
            );
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(&target)
            .with_context(|| format!("không ghi được {}", target.display()))?;
        std::io::copy(&mut entry, &mut out)
            .with_context(|| format!("không giải nén được {}", target.display()))?;
        written += 1;
    }
    if written == 0 {
        bail!("gói OCR rỗng");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn finds_pack_prefix_and_extracts() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("pack.zip");
        make_zip(
            &zip_path,
            &[
                ("Tesseract-OCR/tesseract.exe", b"fake exe"),
                ("Tesseract-OCR/tessdata/vie.traineddata", b"fake data"),
                ("Tesseract-OCR/tessdata/eng.traineddata", b"eng"),
                ("Tesseract-OCR/README.txt", b"readme"),
                ("docs/ignored.txt", b"ignored"),
            ],
        );
        let dest = dir.path().join("out");
        extract_pack(&zip_path, &dest).unwrap();
        assert!(dest.join("tesseract.exe").is_file());
        assert!(dest.join("tessdata").join("vie.traineddata").is_file());
        assert!(dest.join("tessdata").join("eng.traineddata").is_file());
        assert!(dest.join("README.txt").is_file());
        assert!(!dest.join("docs").exists());
    }

    #[test]
    fn rejects_zip_without_vietnamese_data() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("pack.zip");
        make_zip(
            &zip_path,
            &[
                ("tesseract.exe", b"fake exe"),
                ("tessdata/eng.traineddata", b"eng"),
            ],
        );
        let error = extract_pack(&zip_path, &dir.path().join("out")).unwrap_err();
        assert!(format!("{error:#}").contains("vie.traineddata"));
    }

    #[test]
    fn rejects_zip_without_exe() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("pack.zip");
        make_zip(&zip_path, &[("tessdata/vie.traineddata", b"vie")]);
        let error = extract_pack(&zip_path, &dir.path().join("out")).unwrap_err();
        assert!(format!("{error:#}").contains("tesseract.exe"));
    }

    #[test]
    fn rejects_parent_directory_entries() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("pack.zip");
        make_zip(
            &zip_path,
            &[
                ("tesseract.exe", b"fake exe"),
                ("tessdata/vie.traineddata", b"vie"),
                ("../escape.txt", b"escape"),
            ],
        );
        let error = extract_pack(&zip_path, &dir.path().join("out")).unwrap_err();
        assert!(format!("{error:#}").contains("không an toàn"));
    }

    #[test]
    fn detects_vietnamese_language() {
        let engine = Engine {
            dir: PathBuf::from("."),
            exe: PathBuf::from("tesseract.exe"),
            tessdata: None,
            version: "tesseract 5".into(),
            languages: vec!["eng".into(), "vie".into()],
            source: "managed",
        };
        assert!(engine.has_vietnamese());
        assert_eq!(engine.language_arg(), "vie+eng");
        assert_eq!(engine.language_label(), "vi-VN (Tesseract)");
    }

    #[test]
    fn installed_pack_manifest_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_installed_pack(dir.path()).is_none());
        let pack = InstalledPack {
            name: "Tesseract 5.5.6 + vie/eng (tessdata_fast)".into(),
            version: Some("5.5.6.20261219".into()),
            catalog_id: Some("tesseract-vie-fast".into()),
            license: Some("Apache-2.0".into()),
            source: Some("tesseract-ocr/tesseract + tesseract-ocr/tessdata_fast".into()),
        };
        write_installed_pack(dir.path(), &pack).unwrap();
        assert_eq!(read_installed_pack(dir.path()).as_ref(), Some(&pack));
        assert!(dir.path().join(PACK_MANIFEST).is_file());
    }

    #[test]
    fn auto_install_metadata_is_pinned_and_https() {
        let info = auto_install_info();
        assert_eq!(info.version, TESSERACT_BUILD);
        assert_eq!(info.license, "Apache-2.0");
        assert!(info.source.contains("tessdata_fast"));
        assert!(info.source_url.starts_with("https://"));
        assert_eq!(info.languages, vec!["vie".to_string(), "eng".to_string()]);
        let expected = SEVENZIP_STANDALONE.byte_size
            + SEVENZIP_BUNDLE.byte_size
            + TESSERACT_SIZE
            + LANG_FILES.iter().map(|file| file.byte_size).sum::<u64>();
        assert_eq!(info.approx_download_bytes, expected);
        assert_eq!(total_download_bytes(), expected);
        for file in [&SEVENZIP_STANDALONE, &SEVENZIP_BUNDLE, &INSTALLER]
            .into_iter()
            .chain(LANG_FILES)
        {
            assert!(file.url.starts_with("https://"));
            assert_eq!(file.sha256.len(), 64);
            assert!(file.sha256.chars().all(|ch| ch.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn verifies_pinned_size_and_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.bin");
        fs::write(&path, b"abc").unwrap();
        let good = PinnedFile {
            file_name: "sample.bin",
            url: "https://example.invalid/sample.bin",
            byte_size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        verify_pinned(&path, &good).unwrap();
        assert_eq!(
            sha256_file(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let wrong_size = PinnedFile {
            byte_size: 4,
            ..good
        };
        let error = verify_pinned(&path, &wrong_size).unwrap_err();
        assert!(format!("{error:#}").contains("sai kích thước"));

        let wrong_hash = PinnedFile {
            sha256: "0000000000000000000000000000000000000000000000000000000000000000",
            ..good
        };
        let error = verify_pinned(&path, &wrong_hash).unwrap_err();
        assert!(format!("{error:#}").contains("SHA-256"));

        let missing = dir.path().join("missing.bin");
        assert!(verify_pinned(&missing, &good).is_err());
    }

    #[test]
    fn download_pinned_rejects_non_https_and_network_failure() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("file.bin");
        let insecure = PinnedFile {
            file_name: "file.bin",
            url: "http://example.invalid/file.bin",
            byte_size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let error =
            download_pinned(&insecure, &dest, "stage", "msg", 0, 10, &mut |_| {}).unwrap_err();
        assert!(format!("{error:#}").contains("HTTPS"));
        assert!(!dest.exists());

        // A local HTTPS URL that cannot connect must fail cleanly and leave no
        // partial file behind (uses curl's pinned timeout only for connect).
        let unreachable = PinnedFile {
            file_name: "missing.bin",
            url: "https://127.0.0.1:1/missing.bin",
            byte_size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        if cfg!(windows) {
            let error = download_pinned(&unreachable, &dest, "stage", "msg", 0, 10, &mut |_| {})
                .unwrap_err();
            assert!(format!("{error:#}").contains("thất bại"));
            assert!(!dest.exists());
        }
    }

    #[test]
    fn failed_install_keeps_existing_pack_and_cleans_staging() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ocr");
        let existing = root.join(PACK_DIR);
        fs::create_dir_all(&existing).unwrap();
        fs::write(existing.join("marker.txt"), b"old pack").unwrap();

        // Contains tesseract.exe + vie.traineddata, but the fake exe cannot
        // run, so validation fails and the old pack must stay untouched.
        let zip_path = dir.path().join("flowly-ocr-vi-fast.zip");
        make_zip(
            &zip_path,
            &[
                ("tesseract.exe", b"fake exe"),
                ("tessdata/vie.traineddata", b"fake vie"),
            ],
        );
        let error = install_from_zip_at(&zip_path, &root).unwrap_err();
        assert!(format!("{error:#}").contains("không chạy được"));
        assert!(existing.join("marker.txt").is_file());
        let staging_left: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("tesseract.new-")
            })
            .collect();
        assert!(staging_left.is_empty());

        // An invalid zip never touches the existing pack either.
        let bad = dir.path().join("bad.zip");
        fs::write(&bad, b"not a zip").unwrap();
        assert!(install_from_zip_at(&bad, &root).is_err());
        assert!(existing.join("marker.txt").is_file());

        // Removing an app-managed pack deletes only its folder.
        let removed = root.join("kept.txt");
        fs::write(&removed, b"outside tesseract dir").unwrap();
        assert!(remove_pack_at(&root).unwrap());
        assert!(!existing.exists());
        assert!(removed.is_file());
        assert!(!remove_pack_at(&root).unwrap());
    }
}
