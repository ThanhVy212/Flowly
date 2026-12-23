//! Optional Tesseract OCR pack.
//!
//! Windows does not ship a Vietnamese OCR language pack, so the built-in
//! [`Windows.Media.Ocr`](crate::read_receipt) engine falls back to `en-US` and
//! loses diacritics. Users who need exact Vietnamese text can install
//! [Tesseract](https://github.com/tesseract-ocr/tesseract) with
//! `vie.traineddata` **separately** from Flowly:
//!
//! * a normal Tesseract installation (Program Files / PATH) is detected
//!   automatically, or
//! * a `.zip` pack is installed into `%APPDATA%\xu\ocr\tesseract` from the
//!   Settings screen and can be removed there again.
//!
//! Nothing is downloaded by the app: the user chooses the pack file. The
//! engine is only used when `vie` is actually available; otherwise the app
//! keeps using Windows OCR.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

/// Sub-folder of the app data directory that holds an app-managed pack.
const PACK_DIR: &str = "tesseract";
/// Sub-folder scanned for local pack `.zip` files (the pack library).
const LIBRARY_DIR: &str = "library";
/// Metadata written inside an app-managed pack after a successful install.
const PACK_MANIFEST: &str = "flowly-pack.json";
/// Refuse absurd packs (a full Tesseract install is ~50 MB).
const MAX_PACK_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PACK_ENTRIES: usize = 5_000;
/// Only scan a sensible number of archives in the local library folder.
const MAX_LIBRARY_PACKS: usize = 100;

/// One known Vietnamese OCR pack offered by the built-in catalog. The catalog
/// is metadata only: Flowly never downloads anything; a local zip with one of
/// `file_names` in [`library_dir`] becomes installable with one click.
struct CatalogSpec {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    license: &'static str,
    source: &'static str,
    source_url: &'static str,
    approx_size: &'static str,
    file_names: &'static [&'static str],
}

const CATALOG: &[CatalogSpec] = &[
    CatalogSpec {
        id: "tesseract-vie-fast",
        name: "Tesseract + vie (tessdata_fast)",
        description:
            "Bản gọn, đọc nhanh; tạo từ Tesseract 5 for Windows và bộ tessdata_fast của tesseract-ocr (khuyên dùng cho hóa đơn).",
        license: "Apache-2.0",
        source: "tesseract-ocr/tesseract + tesseract-ocr/tessdata_fast",
        source_url: "https://github.com/tesseract-ocr/tessdata_fast",
        approx_size: "~25–40 MB",
        file_names: &["flowly-ocr-vi-fast.zip", "flowly-ocr-vi.zip"],
    },
    CatalogSpec {
        id: "tesseract-vie-best",
        name: "Tesseract + vie (tessdata_best)",
        description:
            "Bản chính xác hơn nhưng nặng và đọc chậm hơn; tạo từ Tesseract 5 for Windows và bộ tessdata_best.",
        license: "Apache-2.0",
        source: "tesseract-ocr/tesseract + tesseract-ocr/tessdata_best",
        source_url: "https://github.com/tesseract-ocr/tessdata_best",
        approx_size: "~50–70 MB",
        file_names: &["flowly-ocr-vi-best.zip"],
    },
];

/// Metadata Flowly writes inside an app-managed pack after a successful
/// install so the Settings screen can show where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPack {
    /// Original zip file name (used to match library/catalog entries).
    pub zip_name: String,
    /// Built-in catalog entry, when the zip file name matched one.
    pub catalog_id: Option<String>,
    pub license: Option<String>,
    pub source: Option<String>,
}

/// A `.zip` found in the local OCR pack library folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPack {
    pub file_name: String,
    pub path: String,
    pub byte_size: u64,
    /// `tessdata/*.traineddata` languages found in the zip.
    pub languages: Vec<String>,
    /// Ready to install: contains `tesseract.exe` and `vie.traineddata`.
    pub valid: bool,
    /// Why the zip is not installable (missing exe/vie, bad zip, ...).
    pub problem: Option<String>,
    /// Built-in catalog entry this file name belongs to, if any.
    pub catalog_id: Option<String>,
    /// True when this file is the installed app-managed pack.
    pub installed: bool,
}

/// One entry of the built-in Vietnamese OCR pack catalog.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackCatalogEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub languages: Vec<String>,
    pub license: String,
    pub source: String,
    pub source_url: String,
    pub approx_size: String,
    /// File names looked up in the local library folder.
    pub file_names: Vec<String>,
    /// `active`, `available`, `invalid` or `missing`.
    pub status: String,
    /// Zip found in the library folder for this entry, if any.
    pub local_path: Option<String>,
}

/// Result of inspecting a `.zip` pack without extracting it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackZipInfo {
    pub has_exe: bool,
    pub languages: Vec<String>,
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
    /// `managed` (installed from a zip into the app data folder), `env`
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
    /// Folder scanned for local pack `.zip` files.
    pub library_dir: String,
    /// Pack zips currently in the local library folder.
    pub library: Vec<LibraryPack>,
    /// Built-in catalog of known Vietnamese OCR packs (metadata only).
    pub catalog: Vec<PackCatalogEntry>,
    /// Metadata of the installed app-managed pack, when known.
    pub installed_pack: Option<InstalledPack>,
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
        self.languages.iter().any(|lang| lang.eq_ignore_ascii_case("vie"))
    }

    fn language_arg(&self) -> String {
        let has = |tag: &str| self.languages.iter().any(|lang| lang.eq_ignore_ascii_case(tag));
        match (has("vie"), has("eng")) {
            (true, true) => "vie+eng".to_string(),
            (true, false) => "vie".to_string(),
            (false, true) => "eng".to_string(),
            (false, false) => self.languages.first().cloned().unwrap_or_else(|| "eng".to_string()),
        }
    }

    fn language_label(&self) -> String {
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

/// Local OCR pack library: `%APPDATA%\xu\ocr\library`.
///
/// The user puts zip packs built by `scripts/make-ocr-pack.ps1` (or any
/// Flowly-compatible pack) here; Flowly lists and installs them locally and
/// never downloads from the network.
pub fn library_dir() -> Result<PathBuf> {
    Ok(pack_root()?.join(LIBRARY_DIR))
}

fn catalog_spec_for_file(file_name: &str) -> Option<&'static CatalogSpec> {
    CATALOG.iter().find(|spec| {
        spec.file_names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(file_name))
    })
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

/// Read the central directory of a pack zip and report which traineddata
/// languages and `tesseract.exe` it contains, without extracting anything.
pub fn inspect_zip(zip_path: &Path) -> Result<PackZipInfo> {
    let file = fs::File::open(zip_path)
        .with_context(|| format!("không mở được file zip: {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("file không phải zip hợp lệ")?;
    if archive.len() > MAX_PACK_ENTRIES {
        bail!("gói OCR có quá nhiều file (>{MAX_PACK_ENTRIES})");
    }
    let mut names = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        names.push(entry.name()?.to_string());
    }
    let prefix = pack_prefix(&names);
    let has_exe = prefix.is_some();
    let prefix_lower = prefix.unwrap_or_default().to_ascii_lowercase();
    let tessdata_prefix = format!("{prefix_lower}tessdata/");
    let mut languages: Vec<String> = Vec::new();
    for name in &names {
        let normalized = normalize_entry(name).to_ascii_lowercase();
        let Some(rest) = normalized.strip_prefix(&tessdata_prefix) else {
            continue;
        };
        let Some(lang) = rest.strip_suffix(".traineddata") else {
            continue;
        };
        if lang.is_empty() || lang.contains('/') || lang.contains('\\') {
            continue;
        }
        if !lang
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        {
            continue;
        }
        languages.push(lang.to_string());
    }
    languages.sort();
    languages.dedup();
    Ok(PackZipInfo { has_exe, languages })
}

fn scan_library(dir: &Path, installed: Option<&InstalledPack>) -> Vec<LibraryPack> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
        .collect();
    paths.sort_by_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    });
    paths.truncate(MAX_LIBRARY_PACKS);

    paths
        .into_iter()
        .map(|path| {
            let file_name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            let byte_size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
            let (languages, problem) = match inspect_zip(&path) {
                Ok(info) => {
                    let has_vie = info
                        .languages
                        .iter()
                        .any(|lang| lang.eq_ignore_ascii_case("vie"));
                    let problem = if !info.has_exe {
                        Some("thiếu tesseract.exe".to_string())
                    } else if !has_vie {
                        Some("thiếu tessdata/vie.traineddata".to_string())
                    } else {
                        None
                    };
                    (info.languages, problem)
                }
                Err(error) => (Vec::new(), Some(format!("{error:#}"))),
            };
            let valid = problem.is_none();
            LibraryPack {
                catalog_id: catalog_spec_for_file(&file_name).map(|spec| spec.id.to_string()),
                installed: installed.is_some_and(|pack| pack.zip_name.eq_ignore_ascii_case(&file_name)),
                file_name,
                path: path.display().to_string(),
                byte_size,
                languages,
                valid,
                problem,
            }
        })
        .collect()
}

fn catalog_entries(
    installed: Option<&InstalledPack>,
    library: &[LibraryPack],
) -> Vec<PackCatalogEntry> {
    CATALOG
        .iter()
        .map(|spec| {
            let local = library
                .iter()
                .find(|pack| pack.catalog_id.as_deref() == Some(spec.id));
            let is_active =
                installed.and_then(|pack| pack.catalog_id.as_deref()) == Some(spec.id);
            let status = if is_active {
                "active"
            } else if let Some(pack) = local {
                if pack.valid { "available" } else { "invalid" }
            } else {
                "missing"
            };
            PackCatalogEntry {
                id: spec.id.to_string(),
                name: spec.name.to_string(),
                description: spec.description.to_string(),
                languages: vec!["vie".to_string(), "eng".to_string()],
                license: spec.license.to_string(),
                source: spec.source.to_string(),
                source_url: spec.source_url.to_string(),
                approx_size: spec.approx_size.to_string(),
                file_names: spec.file_names.iter().map(|name| name.to_string()).collect(),
                status: status.to_string(),
                local_path: local.map(|pack| pack.path.clone()),
            }
        })
        .collect()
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
                Path::new(local.trim()).join("Programs").join("Tesseract-OCR"),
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

fn base_command(exe: &Path, tessdata: Option<&Path>) -> Command {
    let mut cmd = Command::new(exe);
    if let Some(dir) = tessdata {
        cmd.arg("--tessdata-dir").arg(dir);
    }
    // Never flash a console window when the GUI shells out.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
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
    let output = base_command(exe, tessdata).arg("--list-langs").output().ok()?;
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

/// OCR an image with Tesseract. The image is re-encoded to PNG first so WebP
/// receipts work even when Leptonica was built without WebP support.
pub fn recognize(engine: &Engine, image_path: &Path) -> Result<(String, String)> {
    let image = image::open(image_path)
        .with_context(|| format!("không đọc được ảnh: {}", image_path.display()))?;
    let mut temp = tempfile::Builder::new()
        .prefix("flowly-ocr-")
        .suffix(".png")
        .tempfile()
        .context("không tạo được file tạm cho OCR")?;
    image
        .write_to(&mut temp, image::ImageFormat::Png)
        .context("không chuyển được ảnh sang PNG")?;
    temp.flush().ok();

    let output = base_command(&engine.exe, engine.tessdata.as_deref())
        .arg(temp.path())
        .arg("stdout")
        .args(["--psm", "6", "-l", &engine.language_arg()])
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
    let text = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    Ok((text, engine.language_label()))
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
    let library_folder = library_dir().ok();
    let library = library_folder
        .as_deref()
        .map(|dir| scan_library(dir, installed_pack.as_ref()))
        .unwrap_or_default();
    let catalog = catalog_entries(installed_pack.as_ref(), &library);
    OcrStatus {
        windows_languages,
        tesseract,
        active: if active.is_some() { "tesseract" } else { "windows" }.to_string(),
        active_language,
        pack_dir: pack_dir.map(|dir| dir.display().to_string()),
        pack_managed: active.map(|engine| engine.source == "managed").unwrap_or(false),
        library_dir: library_folder
            .map(|dir| dir.display().to_string())
            .unwrap_or_default(),
        library,
        catalog,
        installed_pack,
    }
}

/// Install a pack from a `.zip` into `%APPDATA%\xu\ocr\tesseract`.
///
/// The zip must contain `tesseract.exe` and `tessdata/vie.traineddata`
/// (optionally inside one top-level folder, e.g. `Tesseract-OCR/`). The pack is
/// extracted to a staging folder, validated by actually running it, and only
/// then swapped in, so a broken download never replaces a working pack.
pub fn install_from_zip(zip_path: &Path) -> Result<OcrStatus> {
    install_from_zip_at(zip_path, &pack_root()?)?;
    Ok(status())
}

fn install_from_zip_at(zip_path: &Path, root: &Path) -> Result<()> {
    let zip_name = zip_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| zip_path.display().to_string());
    let spec = catalog_spec_for_file(&zip_name);
    let recorded_pack = InstalledPack {
        zip_name,
        catalog_id: spec.map(|spec| spec.id.to_string()),
        license: spec.map(|spec| spec.license.to_string()),
        source: spec.map(|spec| spec.source.to_string()),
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
            bail!(
                "gói OCR thiếu tessdata/vie.traineddata nên không đọc được dấu tiếng Việt"
            );
        }
        write_installed_pack(&staging, &recorded_pack)?;
        let dest = root.join(PACK_DIR);
        if dest.exists() {
            fs::remove_dir_all(&dest).context("không xoá được gói OCR cũ")?;
        }
        fs::rename(&staging, &dest).context("không chuyển được gói OCR vào thư mục dữ liệu")?;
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
            if best.as_ref().map(|(best_depth, _)| depth < *best_depth).unwrap_or(true) {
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
        if !normalized
            .to_ascii_lowercase()
            .starts_with(&prefix_lower)
        {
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
            bail!("gói OCR quá lớn (giải nén vượt quá {} MB)", MAX_PACK_BYTES / 1024 / 1024);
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
    use zip::write::SimpleFileOptions;

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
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
    fn inspects_pack_zip_without_extracting() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("flowly-ocr-vi-fast.zip");
        make_zip(
            &zip_path,
            &[
                ("Tesseract-OCR/tesseract.exe", b"exe"),
                ("Tesseract-OCR/tessdata/vie.traineddata", b"vie"),
                ("Tesseract-OCR/tessdata/eng.traineddata", b"eng"),
                ("Tesseract-OCR/tessdata/configs.txt", b"not a language"),
            ],
        );
        let info = inspect_zip(&zip_path).unwrap();
        assert!(info.has_exe);
        assert_eq!(info.languages, vec!["eng".to_string(), "vie".to_string()]);

        let no_exe = dir.path().join("data-only.zip");
        make_zip(&no_exe, &[("tessdata/vie.traineddata", b"vie")]);
        let info = inspect_zip(&no_exe).unwrap();
        assert!(!info.has_exe);
        assert_eq!(info.languages, vec!["vie".to_string()]);

        let broken = dir.path().join("broken.zip");
        fs::write(&broken, b"not a zip file").unwrap();
        assert!(inspect_zip(&broken).is_err());
    }

    #[test]
    fn library_lists_local_packs_and_catalog_statuses() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        fs::create_dir_all(&library).unwrap();
        make_zip(
            &library.join("flowly-ocr-vi-fast.zip"),
            &[
                ("tesseract.exe", b"exe"),
                ("tessdata/vie.traineddata", b"vie"),
                ("tessdata/eng.traineddata", b"eng"),
            ],
        );
        make_zip(
            &library.join("flowly-ocr-vi-best.zip"),
            &[("tesseract.exe", b"exe")],
        );
        make_zip(
            &library.join("my-own-pack.zip"),
            &[
                ("Tesseract/tesseract.exe", b"exe"),
                ("Tesseract/tessdata/vie.traineddata", b"vie"),
            ],
        );
        fs::write(library.join("broken.zip"), b"not a zip").unwrap();
        fs::write(library.join("notes.txt"), b"ignored").unwrap();
        let installed = InstalledPack {
            zip_name: "flowly-ocr-vi-fast.zip".into(),
            catalog_id: Some("tesseract-vie-fast".into()),
            license: Some("Apache-2.0".into()),
            source: Some("tesseract-ocr/tesseract + tesseract-ocr/tessdata_fast".into()),
        };

        let packs = scan_library(&library, Some(&installed));
        let names: Vec<&str> = packs.iter().map(|pack| pack.file_name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "broken.zip",
                "flowly-ocr-vi-best.zip",
                "flowly-ocr-vi-fast.zip",
                "my-own-pack.zip"
            ]
        );

        let broken = &packs[0];
        assert!(!broken.valid);
        assert!(broken.problem.is_some());
        assert!(broken.catalog_id.is_none());

        let best = &packs[1];
        assert!(!best.valid);
        assert_eq!(best.catalog_id.as_deref(), Some("tesseract-vie-best"));
        assert!(best.problem.as_deref().unwrap_or("").contains("vie.traineddata"));

        let fast = &packs[2];
        assert!(fast.valid);
        assert!(fast.installed);
        assert_eq!(fast.catalog_id.as_deref(), Some("tesseract-vie-fast"));
        assert_eq!(fast.languages, vec!["eng".to_string(), "vie".to_string()]);

        let own = &packs[3];
        assert!(own.valid);
        assert!(!own.installed);
        assert!(own.catalog_id.is_none());
        assert_eq!(own.languages, vec!["vie".to_string()]);

        let catalog = catalog_entries(Some(&installed), &packs);
        assert_eq!(catalog.len(), CATALOG.len());
        let fast_entry = catalog
            .iter()
            .find(|entry| entry.id == "tesseract-vie-fast")
            .unwrap();
        assert_eq!(fast_entry.status, "active");
        assert_eq!(
            fast_entry.local_path.as_deref(),
            Some(fast.path.as_str())
        );
        assert_eq!(fast_entry.license, "Apache-2.0");
        assert!(fast_entry.languages.contains(&"vie".to_string()));
        let best_entry = catalog
            .iter()
            .find(|entry| entry.id == "tesseract-vie-best")
            .unwrap();
        assert_eq!(best_entry.status, "invalid");
        assert!(best_entry.local_path.is_some());

        // Without a managed pack the valid local zip is just available.
        let catalog = catalog_entries(None, &packs);
        let fast_entry = catalog
            .iter()
            .find(|entry| entry.id == "tesseract-vie-fast")
            .unwrap();
        assert_eq!(fast_entry.status, "available");

        // An empty/missing library folder lists no packs and all catalog
        // entries stay missing (nothing is ever downloaded automatically).
        let empty = scan_library(&dir.path().join("nope"), None);
        assert!(empty.is_empty());
        let missing = catalog_entries(None, &[]);
        assert!(missing.iter().all(|entry| entry.status == "missing"));
        assert!(missing.iter().all(|entry| entry.local_path.is_none()));
    }

    #[test]
    fn installed_pack_manifest_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_installed_pack(dir.path()).is_none());
        let pack = InstalledPack {
            zip_name: "flowly-ocr-vi-fast.zip".into(),
            catalog_id: Some("tesseract-vie-fast".into()),
            license: Some("Apache-2.0".into()),
            source: Some("tesseract-ocr/tesseract + tesseract-ocr/tessdata_fast".into()),
        };
        write_installed_pack(dir.path(), &pack).unwrap();
        assert_eq!(read_installed_pack(dir.path()).as_ref(), Some(&pack));
        assert!(dir.path().join(PACK_MANIFEST).is_file());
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
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("tesseract.new-"))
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
