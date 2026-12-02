#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod downloader;
mod extractor;
mod image;

use anyhow::{bail, Context, Result};
use chrono::Local;
use downloader::{download_and_verify, DownloadSpec};
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Stroke, Vec2};
use reqwest::blocking::Client;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Instant;
use zip::ZipArchive;

#[derive(PartialEq)]
enum Step {
    Confirm,
    Building,
    Done,
    Error(String),
}

struct WinBuilderApp {
    step: Step,
    output_dir: PathBuf,
    status_log: Vec<String>,
    current_status: String,
    current_step_num: usize,
    sub_progress: f32,
    build_started_at: Option<Instant>,
    build_duration_secs: u64,
    copied_feedback_until: Option<Instant>,
    rx: Option<Receiver<BuildMsg>>,
    finished_image: Option<PathBuf>,
}

enum BuildMsg {
    Progress(String),
    Completed(PathBuf),
    Failed(String),
}

impl Default for WinBuilderApp {
    fn default() -> Self {
        let default_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            step: Step::Confirm,
            output_dir: default_dir,
            status_log: Vec::new(),
            current_status: "Ready to build.".into(),
            current_step_num: 0,
            sub_progress: 0.0,
            build_started_at: None,
            build_duration_secs: 0,
            copied_feedback_until: None,
            rx: None,
            finished_image: None,
        }
    }
}

impl WinBuilderApp {
    fn start_build(&mut self) {
        self.step = Step::Building;
        self.status_log.clear();
        self.current_status = "Initializing build environment...".into();
        self.current_step_num = 1;
        self.sub_progress = 0.0;
        self.build_started_at = Some(Instant::now());
        self.build_duration_secs = 0;

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let out_dir = self.output_dir.clone();

        thread::spawn(move || {
            let run = || -> Result<PathBuf> {
                let (prog_tx, prog_rx) = mpsc::channel::<String>();
                let fwd_tx = tx.clone();
                thread::spawn(move || {
                    while let Ok(msg) = prog_rx.recv() {
                        let _ = fwd_tx.send(BuildMsg::Progress(msg));
                    }
                });

                let client = Client::builder()
                    .user_agent("gbos86-winbuilder/0.1.1")
                    .build()?;

                let cache_dir = out_dir.join("gbos86-cache");
                let dl_dir = cache_dir.join("dl");
                fs::create_dir_all(&dl_dir)?;

                // Step 1: Repo files from MrGetAccess/gbos-x86_fork
                let _ = prog_tx.send("[Step 1/7] Syncing gbOS86 repository files...".into());
                let repo_root = find_or_download_repo(&client, &dl_dir, &cache_dir, &prog_tx)?;
                let usb_stage = cache_dir.join("usb_stage");
                copy_dir_all(&repo_root.join("usb"), &usb_stage)?;

                // Read Google Recovery URL & SHA-256 from lapis/BUILD
                let lapis_build = fs::read_to_string(repo_root.join("lapis").join("BUILD"))
                    .context("Missing lapis/BUILD")?;
                let google_url = extract_first_https_url(&lapis_build)
                    .context("Could not find Google URL in lapis/BUILD")?;
                let google_sha = fs::read_to_string(repo_root.join("lapis").join("recovery.zip.sha256"))
                    .ok()
                    .and_then(|s| extract_sha256_hex(&s))
                    .or_else(|| extract_sha256_hex(&lapis_build))
                    .unwrap_or_default();

                // Parse build.sh shell variables dynamically
                let build_sh = fs::read_to_string(repo_root.join("build.sh")).unwrap_or_default();
                let vars = parse_shell_vars(&build_sh);

                let (mods_url, mods_sha) = resolve_sh_asset(
                    &vars,
                    "REL",
                    "MODS",
                    "MODS_SHA",
                    "https://github.com/linuxkid473/gbos-x86/releases/download/v40/gbos86-modules-6.18.21-gbos-whl-r5.tar.xz",
                    "67b1b97f64efc2017df685357adc1299e96b047963e3a22a3c20bd87f002db46",
                );

                let (fw_url, fw_sha) = resolve_sh_asset(
                    &vars,
                    "REL_FW",
                    "FW",
                    "FW_SHA",
                    "https://github.com/linuxkid473/gbos-x86/releases/download/v35/gbos86-firmware-12dfe670-sof2026.09.2-r4.tar.xz",
                    "8ad4ce620194e6555fe747bff95eb75b74c3c8f198ff7e3d5280c02f37bb1463",
                );

                let (swr_url, swr_sha) = resolve_sh_asset(
                    &vars,
                    "REL_SWR",
                    "SWR",
                    "SWR_SHA",
                    "https://github.com/linuxkid473/gbos-x86/releases/download/v38/gbos86-swr-r1.tar.xz",
                    "7faaa84e3453523ae80d3792983e13d88324e6ce66367a93260e53541147f66a",
                );

                let (ksu_apk_url, ksu_apk_sha) = resolve_sh_asset(
                    &vars,
                    "REL_KSU",
                    "KSU_APK",
                    "KSU_APK_SHA",
                    "https://github.com/tiann/KernelSU/releases/download/v3.3.1/KernelSU_v3.3.1_32680-release.apk",
                    "b4a059ace71de2fa65cc7f12b1c58d55fc23ab25e057ee4230ce779742abe450",
                );

                let (ksud_url, ksud_sha) = resolve_sh_asset(
                    &vars,
                    "REL_KSU",
                    "KSUD",
                    "KSUD_SHA",
                    "https://github.com/tiann/KernelSU/releases/download/v3.3.1/ksud-x86_64-linux-android",
                    "5324a1e8f2f3c74dc69624c4cd973fb9bc1d5da3614a2f2e694583f73bd13cbd",
                );

                // Step 2: Google Recovery Image (lapis)
                let _ = prog_tx.send("[Step 2/7] Checking Google Recovery Image (lapis, 7.7 GB)...".into());
                let google_spec = DownloadSpec {
                    name: "Google Recovery Image (7.7 GB)",
                    url: Box::leak(google_url.into_boxed_str()),
                    expected_sha256: Box::leak(google_sha.into_boxed_str()),
                    filename: "recovery.zip",
                };
                let recovery_zip = download_and_verify(&client, &google_spec, &dl_dir, &prog_tx)?;

                // Step 3: Resolve live busybox-static URL & download payloads
                let _ = prog_tx.send("[Step 3/7] Resolving busybox-static & downloading payloads...".into());
                let (busybox_url, busybox_sha) = resolve_debian_busybox(&client, &prog_tx)?;

                let bb_spec = DownloadSpec {
                    name: "busybox-static (Debian Trixie)",
                    url: Box::leak(busybox_url.into_boxed_str()),
                    expected_sha256: Box::leak(busybox_sha.into_boxed_str()),
                    filename: "busybox-static.deb",
                };
                let busybox_deb = download_and_verify(&client, &bb_spec, &dl_dir, &prog_tx)?;

                let mods_spec = DownloadSpec {
                    name: "Kernel Modules",
                    url: Box::leak(mods_url.into_boxed_str()),
                    expected_sha256: Box::leak(mods_sha.into_boxed_str()),
                    filename: "gbos86-modules.tar.xz",
                };
                let mods_tar = download_and_verify(&client, &mods_spec, &dl_dir, &prog_tx)?;

                let fw_spec = DownloadSpec {
                    name: "Hardware Firmware",
                    url: Box::leak(fw_url.into_boxed_str()),
                    expected_sha256: Box::leak(fw_sha.into_boxed_str()),
                    filename: "gbos86-firmware.tar.xz",
                };
                let fw_tar = download_and_verify(&client, &fw_spec, &dl_dir, &prog_tx)?;

                let swr_spec = DownloadSpec {
                    name: "SwiftShader Vulkan Driver",
                    url: Box::leak(swr_url.into_boxed_str()),
                    expected_sha256: Box::leak(swr_sha.into_boxed_str()),
                    filename: "gbos86-swr.tar.xz",
                };
                let swr_tar = download_and_verify(&client, &swr_spec, &dl_dir, &prog_tx)?;

                let ksu_apk_spec = DownloadSpec {
                    name: "KernelSU Manager APK",
                    url: Box::leak(ksu_apk_url.into_boxed_str()),
                    expected_sha256: Box::leak(ksu_apk_sha.into_boxed_str()),
                    filename: "manager.apk",
                };
                let ksu_apk = download_and_verify(&client, &ksu_apk_spec, &dl_dir, &prog_tx)?;

                let ksud_spec = DownloadSpec {
                    name: "KernelSU Daemon (ksud)",
                    url: Box::leak(ksud_url.into_boxed_str()),
                    expected_sha256: Box::leak(ksud_sha.into_boxed_str()),
                    filename: "ksud",
                };
                let ksud_bin = download_and_verify(&client, &ksud_spec, &dl_dir, &prog_tx)?;

                // Step 4: Unpack archives + stage optional custom Wi-Fi firmware
                let _ = prog_tx.send(
                    "[Step 4/7] Unpacking modules, firmware, SwiftShader & KernelSU...".into(),
                );
                unpack_tar_xz(&mods_tar, &usb_stage)?;
                unpack_tar_xz(&fw_tar, &usb_stage)?;
                unpack_tar_xz(&swr_tar, &usb_stage)?;

                let ipc4_dir = usb_stage.join("firmware").join("intel").join("sof-ipc4-tplg");
                let ace_dir = usb_stage.join("firmware").join("intel").join("sof-ace-tplg");
                if ipc4_dir.is_dir() {
                    fs::create_dir_all(&ace_dir)?;
                    for entry in fs::read_dir(&ipc4_dir)? {
                        let entry = entry?;
                        let fname = entry.file_name().to_string_lossy().to_string();
                        if fname.starts_with("sof-hda-generic") && fname.ends_with(".tplg") {
                            fs::copy(entry.path(), ace_dir.join(&fname))?;
                        }
                    }
                }

                let ksu_dir = usb_stage.join("ksu");
                fs::create_dir_all(&ksu_dir)?;
                fs::copy(&ksu_apk, ksu_dir.join("manager.apk"))?;
                fs::copy(&ksud_bin, ksu_dir.join("ksud"))?;

                let busybox_bin = cache_dir.join("busybox");
                extract_busybox_from_deb(&busybox_deb, &busybox_bin)?;

                stage_wifi_firmware(&out_dir, &cache_dir, &repo_root, &usb_stage, &prog_tx)?;

                // Step 5: Stream 6 partitions into super.img and generate super.layout (cached on re-runs)
                let super_path = cache_dir.join("super.img");
                let layout_path = cache_dir.join("super.layout");
                let super_valid = super_path.exists()
                    && layout_path.exists()
                    && fs::metadata(&super_path)
                        .map(|m| m.len() > 1_000_000_000)
                        .unwrap_or(false)
                    && fs::metadata(&layout_path)
                        .map(|m| m.len() > 20)
                        .unwrap_or(false);

                if super_valid {
                    let _ = prog_tx.send("[Step 5/7] Using cached super.img and super.layout...".into());
                } else {
                    let _ = prog_tx.send(
                        "[Step 5/7] Streaming 6 partitions from recovery.zip into super.img..."
                            .into(),
                    );
                    extractor::build_super_from_recovery_zip(
                        &recovery_zip,
                        &super_path,
                        &layout_path,
                        &prog_tx,
                    )?;
                }

                // Step 6: Build final GPT + FAT32 disk image
                let date_str = Local::now().format("%Y%m%d").to_string();
                let final_img = out_dir.join(format!("gbOS86-{}.img", date_str));
                let boot_efi = usb_stage.join("out").join("BOOTX64.EFI");

                let _ = prog_tx.send(format!(
                    "[Step 6/7] Building GPT + FAT32 disk image ({})...",
                    final_img.display()
                ));
                image::create_standard_image(
                    &final_img,
                    &boot_efi,
                    &super_path,
                    &layout_path,
                    &usb_stage,
                    &busybox_bin,
                    &prog_tx,
                )?;

                // Step 7: Done
                let _ = prog_tx.send("[Step 7/7] Finished! Image is ready to flash.".into());
                Ok(final_img)
            };

            match run() {
                Ok(path) => {
                    let _ = tx.send(BuildMsg::Completed(path));
                }
                Err(e) => {
                    let _ = tx.send(BuildMsg::Failed(format!("{:#}", e)));
                }
            }
        });
    }
}

fn copy_if_changed(src: &Path, dst: &Path) -> io::Result<bool> {
    let src_meta = fs::metadata(src)?;
    if !src_meta.is_file() {
        return Ok(false);
    }
    if let Ok(dst_meta) = fs::metadata(dst) {
        if dst_meta.is_file()
            && dst_meta.len() == src_meta.len()
            && dst_meta.modified().ok() == src_meta.modified().ok()
        {
            return Ok(false);
        }
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dst)?;
    Ok(true)
}

fn sync_dir_if_changed(src_dir: &Path, dst_dir: &Path) -> io::Result<usize> {
    if !src_dir.is_dir() {
        return Ok(0);
    }
    let mut count = 0;
    for entry in fs::read_dir(src_dir)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst_dir.join(entry.file_name());
        if path.is_dir() {
            count += sync_dir_if_changed(&path, &target)?;
        } else if path.is_file() && copy_if_changed(&path, &target)? {
            count += 1;
        }
    }
    Ok(count)
}

fn find_first_existing_dir(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|p| p.is_dir()).cloned()
}

fn stage_wifi_firmware(
    out_dir: &Path,
    cache_dir: &Path,
    repo_root: &Path,
    usb_stage: &Path,
    prog_tx: &mpsc::Sender<String>,
) -> Result<()> {
    let mut wifi_candidates = Vec::new();
    if let Ok(env_wifi) = std::env::var("WIFI_FW_DIR") {
        wifi_candidates.push(PathBuf::from(env_wifi));
    }
    wifi_candidates.extend([
        out_dir.join("wifi_firmware"),
        out_dir.join("wifi"),
        cache_dir.join("wifi_firmware"),
        repo_root.join("wifi_firmware"),
        repo_root.join("wifi"),
    ]);

    if let Some(wifi_dir) = find_first_existing_dir(&wifi_candidates) {
        let fw_dest = usb_stage.join("firmware").join("iwlwifi");
        let copied = sync_dir_if_changed(&wifi_dir, &fw_dest)?;
        let _ = prog_tx.send(format!(
            "[Wi-Fi] Staged {} file(s) from {} -> {}",
            copied,
            wifi_dir.display(),
            fw_dest.display()
        ));
    }

    Ok(())
}

fn parse_shell_vars(script: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in script.lines() {
        let code = line.split('#').next().unwrap_or("").trim();
        if code.is_empty() {
            continue;
        }
        for stmt in code.split(';') {
            let s = stmt.trim();
            if let Some((k, v)) = s.split_once('=') {
                let key = k.trim();
                if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    let val = v.trim().trim_matches(&['"', '\''][..]).to_string();
                    map.insert(key.to_string(), val);
                }
            }
        }
    }
    map
}

fn resolve_sh_asset(
    vars: &HashMap<String, String>,
    rel_key: &str,
    file_key: &str,
    sha_key: &str,
    default_url: &str,
    default_sha: &str,
) -> (String, String) {
    if let (Some(rel), Some(file)) = (vars.get(rel_key), vars.get(file_key)) {
        if rel.starts_with("https://") && !file.is_empty() {
            let url = format!("{}/{}", rel.trim_end_matches('/'), file);
            let sha = vars.get(sha_key).cloned().unwrap_or_default();
            return (url, sha);
        }
    }
    (default_url.to_string(), default_sha.to_string())
}

fn resolve_debian_busybox(client: &Client, prog_tx: &mpsc::Sender<String>) -> Result<(String, String)> {
    let _ = prog_tx.send("Checking Debian Trixie package index for busybox-static...".into());
    let index_url = "https://deb.debian.org/debian/dists/trixie/main/binary-amd64/Packages.xz";
    let resp = client
        .get(index_url)
        .send()
        .context("Failed to download Debian Trixie Packages.xz")?;

    if !resp.status().is_success() {
        bail!("HTTP {} fetching Debian package index", resp.status());
    }

    let decompressor = xz2::read::XzDecoder::new(resp);
    let reader = BufReader::new(decompressor);

    let mut in_busybox_static = false;
    let mut filename: Option<String> = None;
    let mut sha256: Option<String> = None;

    for line_res in reader.lines() {
        let line = line_res?;
        if line.is_empty() {
            if in_busybox_static {
                break;
            }
            filename = None;
            sha256 = None;
        } else if line == "Package: busybox-static" {
            in_busybox_static = true;
        } else if in_busybox_static {
            if let Some(f) = line.strip_prefix("Filename: ") {
                filename = Some(f.trim().to_string());
            } else if let Some(s) = line.strip_prefix("SHA256: ") {
                sha256 = Some(s.trim().to_string());
            }
        }
    }

    let rel_path = filename.context("busybox-static not found in Debian Trixie index")?;
    let full_url = format!("https://deb.debian.org/debian/{}", rel_path);
    Ok((full_url, sha256.unwrap_or_default()))
}

fn find_or_download_repo(
    client: &Client,
    dl_dir: &Path,
    cache_dir: &Path,
    prog_tx: &mpsc::Sender<String>,
) -> Result<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        for candidate in [cwd.as_path(), cwd.parent().unwrap_or(&cwd)] {
            if candidate.join("lapis").join("BUILD").exists() && candidate.join("usb").exists() {
                let _ = prog_tx.send(format!("Using local repository at {}", candidate.display()));
                return Ok(candidate.to_path_buf());
            }
        }
    }

    let repo_spec = DownloadSpec {
        name: "gbOS86 Repository Archive",
        url: "https://github.com/MrGetAccess/gbos-x86_fork/archive/refs/heads/main.zip",
        expected_sha256: "",
        filename: "gbos-x86_fork-main.zip",
    };
    let repo_zip = download_and_verify(client, &repo_spec, dl_dir, prog_tx)?;
    let _ = prog_tx.send("Extracting repository files...".into());
    unpack_zip(&repo_zip, cache_dir)
}

fn unpack_tar_xz(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = File::open(archive_path)?;
    let decompressor = xz2::read::XzDecoder::new(file);
    let mut archive = tar::Archive::new(decompressor);
    archive.unpack(dest_dir)?;
    Ok(())
}

fn copy_dir_all(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn unpack_zip(zip_path: &Path, dest_dir: &Path) -> Result<PathBuf> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut top_folder: Option<PathBuf> = None;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name() else {
            continue;
        };
        let outpath = dest_dir.join(&rel_path);

        if top_folder.is_none() {
            if let Some(first_comp) = rel_path.components().next() {
                top_folder = Some(dest_dir.join(first_comp.as_os_str()));
            }
        }

        if entry.name().ends_with('/') {
            fs::create_dir_all(&outpath)?;
        } else {
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut outfile = File::create(&outpath)?;
            io::copy(&mut entry, &mut outfile)?;
        }
    }

    top_folder.context("Repository archive was empty")
}

fn extract_first_https_url(text: &str) -> Option<String> {
    for token in text.split(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '=') {
        if token.starts_with("https://") {
            return Some(token.trim_end_matches(&[';', ',', ')'][..]).to_string());
        }
    }
    None
}

fn extract_sha256_hex(text: &str) -> Option<String> {
    for token in text.split(|c: char| !c.is_ascii_hexdigit()) {
        if token.len() == 64 {
            return Some(token.to_lowercase());
        }
    }
    None
}

fn extract_busybox_from_deb(deb_path: &Path, out_bin: &Path) -> Result<()> {
    let deb_file = File::open(deb_path)?;
    let mut archive = ar::Archive::new(deb_file);

    while let Some(entry_res) = archive.next_entry() {
        let mut entry = entry_res?;
        let name = String::from_utf8_lossy(entry.header().identifier()).to_string();

        if name.starts_with("data.tar.zst") {
            let decompressor = zstd::stream::read::Decoder::new(&mut entry)?;
            let mut tar_archive = tar::Archive::new(decompressor);
            for file_res in tar_archive.entries()? {
                let mut file = file_res?;
                let path = file.path()?.to_string_lossy().to_string();
                if path.ends_with("bin/busybox") {
                    let mut out = File::create(out_bin)?;
                    io::copy(&mut file, &mut out)?;
                    return Ok(());
                }
            }
        } else if name.starts_with("data.tar.xz") {
            let decompressor = xz2::read::XzDecoder::new(&mut entry);
            let mut tar_archive = tar::Archive::new(decompressor);
            for file_res in tar_archive.entries()? {
                let mut file = file_res?;
                let path = file.path()?.to_string_lossy().to_string();
                if path.ends_with("bin/busybox") {
                    let mut out = File::create(out_bin)?;
                    io::copy(&mut file, &mut out)?;
                    return Ok(());
                }
            }
        } else if name.starts_with("data.tar") && !name.contains(".xz") && !name.contains(".zst") {
            let mut tar_archive = tar::Archive::new(&mut entry);
            for file_res in tar_archive.entries()? {
                let mut file = file_res?;
                let path = file.path()?.to_string_lossy().to_string();
                if path.ends_with("bin/busybox") {
                    let mut out = File::create(out_bin)?;
                    io::copy(&mut file, &mut out)?;
                    return Ok(());
                }
            }
        }
    }

    bail!("Could not find bin/busybox inside busybox-static .deb")
}

// ============================================================================
// UI Helpers
// ============================================================================

fn format_duration(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    if m > 0 {
        format!("{:02}m {:02}s", m, s)
    } else {
        format!("{:02}s", s)
    }
}

fn extract_pct_from_progress(text: &str) -> Option<f32> {
    let pct_idx = text.find('%')?;
    let prefix = &text[..pct_idx];
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse::<f32>().ok().map(|p| (p / 100.0).clamp(0.0, 1.0))
}

fn free_space_gb(path: &Path) -> Option<f64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        extern "system" {
            fn GetDiskFreeSpaceExW(
                lpDirectoryName: *const u16,
                lpFreeBytesAvailableToCaller: *mut u64,
                lpTotalNumberOfBytes: *mut u64,
                lpTotalNumberOfFreeBytes: *mut u64,
            ) -> i32;
        }
        let mut check_path = path.to_path_buf();
        while !check_path.exists() {
            if !check_path.pop() {
                break;
            }
        }
        let wide: Vec<u16> = check_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            )
        };
        if ok != 0 {
            return Some(free_avail as f64 / 1_073_741_824.0);
        }
    }
    None
}

fn open_in_explorer(path: &Path) {
    #[cfg(windows)]
    {
        if path.is_file() {
            let _ = Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        } else if let Some(parent) = path.parent() {
            let _ = Command::new("explorer").arg(parent).spawn();
        }
    }
}

fn pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(99.0))
        .inner_margin(Vec2::new(10.0, 3.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::proportional(11.0))
                    .strong()
                    .color(fg),
            );
        });
}

fn step_card(ui: &mut egui::Ui, num: &str, title: &str, desc: &str, tag: &str, tag_color: Color32) {
    egui::Frame::none()
        .fill(Color32::from_rgb(18, 22, 33))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(36, 44, 62)))
        .rounding(Rounding::same(8.0))
        .inner_margin(Vec2::new(12.0, 9.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                egui::Frame::none()
                    .fill(Color32::from_rgb(30, 58, 138))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Vec2::new(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(num)
                                .font(FontId::proportional(11.5))
                                .strong()
                                .color(Color32::from_rgb(191, 219, 254)),
                        );
                    });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(title)
                                .font(FontId::proportional(13.0))
                                .strong()
                                .color(Color32::from_rgb(241, 245, 249)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(tag)
                                    .font(FontId::proportional(10.5))
                                    .strong()
                                    .color(tag_color),
                            );
                        });
                    });
                    ui.label(
                        RichText::new(desc)
                            .font(FontId::proportional(11.5))
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                });
            });
        });
}

fn draw_stage_list(ui: &mut egui::Ui, current: usize) {
    let stages = [
        ("Repo", "Sync fork & scripts"),
        ("Recovery", "Google lapis zip"),
        ("Payloads", "Modules & KernelSU"),
        ("Unpack", "Stage drivers & apps"),
        ("Super", "Pack dynamic image"),
        ("Disk", "Write GPT + FAT32"),
        ("Done", "Ready to flash"),
    ];

    ui.vertical(|ui| {
        for (idx, (name, subtitle)) in stages.iter().enumerate() {
            let stage_num = idx + 1;
            let (bg, border, title_col, sub_col, state_tag) = if stage_num < current {
                (
                    Color32::from_rgb(6, 78, 59),
                    Color32::from_rgb(16, 185, 129),
                    Color32::from_rgb(209, 250, 229),
                    Color32::from_rgb(110, 231, 183),
                    "DONE",
                )
            } else if stage_num == current {
                (
                    Color32::from_rgb(30, 58, 138),
                    Color32::from_rgb(59, 130, 246),
                    Color32::WHITE,
                    Color32::from_rgb(191, 219, 254),
                    "ACTIVE",
                )
            } else {
                (
                    Color32::from_rgb(18, 22, 33),
                    Color32::from_rgb(36, 44, 62),
                    Color32::from_rgb(148, 163, 184),
                    Color32::from_rgb(100, 116, 139),
                    "",
                )
            };

            egui::Frame::none()
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, border))
                .rounding(Rounding::same(8.0))
                .inner_margin(Vec2::new(10.0, 6.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(*name)
                                    .font(FontId::proportional(12.5))
                                    .strong()
                                    .color(title_col),
                            );
                            ui.label(
                                RichText::new(*subtitle)
                                    .font(FontId::proportional(10.5))
                                    .color(sub_col),
                            );
                        });
                        if !state_tag.is_empty() {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(state_tag)
                                            .font(FontId::proportional(9.5))
                                            .strong()
                                            .color(sub_col),
                                    );
                                },
                            );
                        }
                    });
                });
            ui.add_space(5.0);
        }
    });
}

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../icon.ico");
    let img = ::image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

impl eframe::App for WinBuilderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    BuildMsg::Progress(text) => {
                        if let Some(rest) = text.strip_prefix("[Step ") {
                            if let Some(num_ch) = rest.chars().next() {
                                if let Some(n) = num_ch.to_digit(10) {
                                    self.current_step_num = n as usize;
                                    self.sub_progress = 0.0;
                                }
                            }
                        }
                        if let Some(pct) = extract_pct_from_progress(&text) {
                            self.sub_progress = pct;
                        }
                        self.current_status = text.clone();
                        if !text.starts_with("Downloading ") {
                            self.status_log.push(text);
                        }
                    }
                    BuildMsg::Completed(path) => {
                        self.current_step_num = 8;
                        self.sub_progress = 1.0;
                        if let Some(started) = self.build_started_at {
                            self.build_duration_secs = started.elapsed().as_secs();
                        }
                        self.finished_image = Some(path);
                        self.step = Step::Done;
                    }
                    BuildMsg::Failed(err) => {
                        if let Some(started) = self.build_started_at {
                            self.build_duration_secs = started.elapsed().as_secs();
                        }
                        self.step = Step::Error(err);
                    }
                }
            }
            ctx.request_repaint();
        }

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(13, 16, 24);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(22, 27, 40);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(33, 41, 60);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(46, 57, 82);
        visuals.selection.bg_fill = Color32::from_rgb(37, 99, 235);
        ctx.set_visuals(visuals);

        let copied_active = self
            .copied_feedback_until
            .map(|t| Instant::now() < t)
            .unwrap_or(false);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);

                // Header + Feature Badges
                ui.label(
                    RichText::new("gbOS86 Windows Image Builder")
                        .font(FontId::proportional(23.0))
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(3.0);
                ui.label(
                    RichText::new(
                        "Native local builder for bootable Googlebook OS (Android 17 x86_64) USB images",
                    )
                    .font(FontId::proportional(12.0))
                    .color(Color32::from_rgb(148, 163, 184)),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.add_space(132.0);
                    pill_badge(
                        ui,
                        "TARGET: LAPIS (x86_64)",
                        Color32::from_rgb(30, 58, 138),
                        Color32::from_rgb(191, 219, 254),
                    );
                    pill_badge(
                        ui,
                        "HOUDINI 17.0 GAME FIX",
                        Color32::from_rgb(6, 78, 59),
                        Color32::from_rgb(167, 243, 208),
                    );
                    pill_badge(
                        ui,
                        "KERNELSU BUILT-IN",
                        Color32::from_rgb(76, 29, 149),
                        Color32::from_rgb(221, 214, 254),
                    );
                });

                ui.add_space(12.0);

                // Main Card
                let card_width = if self.step == Step::Building {
                    740.0
                } else {
                    620.0
                };

                egui::Frame::none()
                    .fill(Color32::from_rgb(21, 26, 38))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(42, 51, 70)))
                    .rounding(Rounding::same(14.0))
                    .inner_margin(Vec2::new(20.0, 18.0))
                    .show(ui, |ui| {
                        ui.set_max_width(card_width);

                        match &self.step {
                            Step::Confirm => {
                                let cache_dir = self.output_dir.join("gbos86-cache");
                                let has_recovery =
                                    cache_dir.join("dl").join("recovery.zip").exists();
                                let has_super = cache_dir.join("super.img").exists();
                                let free_gb = free_space_gb(&self.output_dir);

                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("BUILD PIPELINE OVERVIEW")
                                            .font(FontId::proportional(11.0))
                                            .strong()
                                            .color(Color32::from_rgb(96, 165, 250)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if has_super {
                                                pill_badge(
                                                    ui,
                                                    "FAST REBUILD (CACHE READY)",
                                                    Color32::from_rgb(6, 78, 59),
                                                    Color32::from_rgb(167, 243, 208),
                                                );
                                            } else if has_recovery {
                                                pill_badge(
                                                    ui,
                                                    "RECOVERY.ZIP CACHED",
                                                    Color32::from_rgb(30, 58, 138),
                                                    Color32::from_rgb(191, 219, 254),
                                                );
                                            }
                                        },
                                    );
                                });
                                ui.add_space(8.0);

                                step_card(
                                    ui,
                                    "01",
                                    "Sync Fork & Live Package URLs",
                                    "Pulls MrGetAccess/gbos-x86_fork (with patched Houdini & hook.sh) + Debian busybox.",
                                    "~15 MB",
                                    Color32::from_rgb(147, 197, 253),
                                );
                                ui.add_space(6.0);
                                step_card(
                                    ui,
                                    "02",
                                    "Download & Verify Google Recovery + Payloads",
                                    "Fetches official Google lapis recovery.zip, kernel modules, firmware & KernelSU.",
                                    if has_recovery { "CACHED" } else { "~7.8 GB" },
                                    if has_recovery {
                                        Color32::from_rgb(52, 211, 153)
                                    } else {
                                        Color32::from_rgb(251, 191, 36)
                                    },
                                );
                                ui.add_space(6.0);
                                step_card(
                                    ui,
                                    "03",
                                    "Stream & Pack Android Dynamic Partitions",
                                    "Streams 6 logical partitions directly into liblp v10.0 super.img without unpacking.",
                                    if has_super { "CACHED" } else { "~3.8 GB" },
                                    if has_super {
                                        Color32::from_rgb(52, 211, 153)
                                    } else {
                                        Color32::from_rgb(147, 197, 253)
                                    },
                                );
                                ui.add_space(6.0);
                                step_card(
                                    ui,
                                    "04",
                                    "Assemble Bootable GPT + FAT32 Disk Image",
                                    "Creates EFI & GBOS partitions ready to flash with Rufus or balenaEtcher.",
                                    "~6.3 GB",
                                    Color32::from_rgb(147, 197, 253),
                                );

                                ui.add_space(14.0);
                                ui.separator();
                                ui.add_space(10.0);

                                // Output Directory + Free Disk Space Indicator
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Output & Cache Folder")
                                            .font(FontId::proportional(12.5))
                                            .strong()
                                            .color(Color32::from_rgb(203, 213, 225)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if let Some(gb) = free_gb {
                                                let enough = gb >= 16.0;
                                                let col = if enough {
                                                    Color32::from_rgb(52, 211, 153)
                                                } else {
                                                    Color32::from_rgb(251, 191, 36)
                                                };
                                                let label = if enough {
                                                    format!("{:.1} GB free on drive", gb)
                                                } else {
                                                    format!(
                                                        "Only {:.1} GB free (16 GB recommended)",
                                                        gb
                                                    )
                                                };
                                                ui.label(
                                                    RichText::new(label)
                                                        .font(FontId::proportional(11.5))
                                                        .color(col),
                                                );
                                            }
                                        },
                                    );
                                });

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let avail = ui.available_width();
                                    let box_w = (avail - 96.0).max(200.0);
                                    egui::Frame::none()
                                        .fill(Color32::from_rgb(13, 16, 24))
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            Color32::from_rgb(51, 65, 85),
                                        ))
                                        .rounding(Rounding::same(8.0))
                                        .inner_margin(Vec2::new(10.0, 7.0))
                                        .show(ui, |ui| {
                                            ui.set_width(box_w);
                                            ui.label(
                                                RichText::new(
                                                    self.output_dir.display().to_string(),
                                                )
                                                .monospace()
                                                .size(12.0)
                                                .color(Color32::from_rgb(226, 232, 240)),
                                            );
                                        });
                                    if ui
                                        .add_sized(
                                            [86.0, 30.0],
                                            egui::Button::new("Browse...")
                                                .rounding(Rounding::same(8.0)),
                                        )
                                        .clicked()
                                    {
                                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                            self.output_dir = folder;
                                        }
                                    }
                                });

                                ui.add_space(14.0);
                                ui.vertical_centered(|ui| {
                                    let start_btn = egui::Button::new(
                                        RichText::new("Confirm & Start Build")
                                            .font(FontId::proportional(14.5))
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(37, 99, 235))
                                    .rounding(Rounding::same(8.0));

                                    if ui.add_sized([260.0, 40.0], start_btn).clicked() {
                                        self.start_build();
                                    }
                                });
                            }

                            Step::Building => {
                                let elapsed = self
                                    .build_started_at
                                    .map(|t| t.elapsed().as_secs())
                                    .unwrap_or(0);

                                // Reset to left-to-right top-down layout so nothing centers unexpectedly
                                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                    // Top Status + Overall Progress Bar
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new(&self.current_status)
                                                .font(FontId::proportional(13.0))
                                                .strong()
                                                .color(Color32::WHITE),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Elapsed: {}",
                                                        format_duration(elapsed)
                                                    ))
                                                    .monospace()
                                                    .size(11.5)
                                                    .color(Color32::from_rgb(148, 163, 184)),
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(8.0);

                                    let base =
                                        (self.current_step_num.saturating_sub(1) as f32) / 7.0;
                                    let overall =
                                        (base + (self.sub_progress / 7.0)).clamp(0.03, 0.99);
                                    ui.add(
                                        egui::ProgressBar::new(overall)
                                            .desired_width(ui.available_width())
                                            .show_percentage()
                                            .animate(true),
                                    );

                                    ui.add_space(14.0);

                                    // Split Columns: Left = Stage Checklist, Right = Left-Indented Live Log
                                    ui.horizontal_top(|ui| {
                                        // LEFT COLUMN: Stage list (green when done, blue when active, no numbers)
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(220.0, 365.0),
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| {
                                                ui.label(
                                                    RichText::new("BUILD STAGES")
                                                        .font(FontId::proportional(10.5))
                                                        .strong()
                                                        .color(Color32::from_rgb(148, 163, 184)),
                                                );
                                                ui.add_space(6.0);
                                                draw_stage_list(ui, self.current_step_num.max(1));
                                            },
                                        );

                                        ui.add_space(12.0);

                                        // RIGHT COLUMN: Live Build Log (strictly left-aligned & indented)
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(ui.available_width(), 365.0),
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new("LIVE BUILD LOG")
                                                            .font(FontId::proportional(10.5))
                                                            .strong()
                                                            .color(Color32::from_rgb(
                                                                148, 163, 184,
                                                            )),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            let copy_lbl = if copied_active {
                                                                "Copied"
                                                            } else {
                                                                "Copy Log"
                                                            };
                                                            if ui
                                                                .add(
                                                                    egui::Button::new(
                                                                        RichText::new(copy_lbl)
                                                                            .size(11.0),
                                                                    )
                                                                    .rounding(Rounding::same(5.0)),
                                                                )
                                                                .clicked()
                                                            {
                                                                ctx.copy_text(
                                                                    self.status_log.join("\n"),
                                                                );
                                                                self.copied_feedback_until = Some(
                                                                    Instant::now()
                                                                        + std::time::Duration::from_secs(2),
                                                                );
                                                            }
                                                        },
                                                    );
                                                });
                                                ui.add_space(6.0);

                                                egui::Frame::none()
                                                    .fill(Color32::from_rgb(11, 14, 21))
                                                    .stroke(Stroke::new(
                                                        1.0_f32,
                                                        Color32::from_rgb(38, 46, 62),
                                                    ))
                                                    .rounding(Rounding::same(8.0))
                                                    .inner_margin(Vec2::new(14.0, 10.0))
                                                    .show(ui, |ui| {
                                                        ui.set_min_height(332.0);
                                                        egui::ScrollArea::vertical()
                                                            .max_height(332.0)
                                                            .stick_to_bottom(true)
                                                            .show(ui, |ui| {
                                                                ui.with_layout(
                                                                    egui::Layout::top_down(
                                                                        egui::Align::Min,
                                                                    ),
                                                                    |ui| {
                                                                        ui.set_width(
                                                                            ui.available_width(),
                                                                        );
                                                                        for line in
                                                                            &self.status_log
                                                                        {
                                                                            let is_step = line
                                                                                .starts_with(
                                                                                    "[Step ",
                                                                                );
                                                                            let line_color =
                                                                                if is_step {
                                                                                    Color32::from_rgb(
                                                                                        147, 197,
                                                                                        253,
                                                                                    )
                                                                                } else if line
                                                                                    .starts_with(
                                                                                        "[Wi-Fi]",
                                                                                    )
                                                                                {
                                                                                    Color32::from_rgb(
                                                                                        110, 231,
                                                                                        183,
                                                                                    )
                                                                                } else {
                                                                                    Color32::from_rgb(
                                                                                        180, 195,
                                                                                        215,
                                                                                    )
                                                                                };
                                                                            let formatted =
                                                                                if is_step {
                                                                                    format!(
                                                                                        "> {}",
                                                                                        line
                                                                                    )
                                                                                } else {
                                                                                    format!(
                                                                                        "    {}",
                                                                                        line
                                                                                    )
                                                                                };
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    formatted,
                                                                                )
                                                                                .monospace()
                                                                                .size(11.5)
                                                                                .color(line_color),
                                                                            );
                                                                        }
                                                                    },
                                                                );
                                                            });
                                                    });
                                            },
                                        );
                                    });
                                });
                            }

                            Step::Done => {
                                ui.vertical_centered(|ui| {
                                    pill_badge(
                                        ui,
                                        &format!(
                                            "COMPLETED IN {}",
                                            format_duration(self.build_duration_secs)
                                        ),
                                        Color32::from_rgb(6, 78, 59),
                                        Color32::from_rgb(167, 243, 208),
                                    );
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("gbOS86 Image Ready to Flash")
                                            .font(FontId::proportional(19.0))
                                            .strong()
                                            .color(Color32::from_rgb(52, 211, 153)),
                                    );
                                    ui.add_space(10.0);

                                    if let Some(img) = &self.finished_image {
                                        let size_gb = fs::metadata(img)
                                            .map(|m| m.len() as f64 / 1_073_741_824.0)
                                            .unwrap_or(0.0);
                                        egui::Frame::none()
                                            .fill(Color32::from_rgb(13, 16, 24))
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                Color32::from_rgb(45, 55, 72),
                                            ))
                                            .rounding(Rounding::same(8.0))
                                            .inner_margin(Vec2::new(14.0, 10.0))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(img.display().to_string())
                                                        .monospace()
                                                        .size(12.0)
                                                        .color(Color32::WHITE),
                                                );
                                                if size_gb > 0.0 {
                                                    ui.add_space(2.0);
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "Image size: {:.2} GB (GPT + EFI + GBOS FAT32)",
                                                            size_gb
                                                        ))
                                                        .size(11.5)
                                                        .color(Color32::from_rgb(148, 163, 184)),
                                                    );
                                                }
                                            });

                                        ui.add_space(10.0);
                                        ui.horizontal(|ui| {
                                            ui.add_space(125.0);
                                            let open_btn = egui::Button::new(
                                                RichText::new("Open Output Folder")
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(Color32::from_rgb(37, 99, 235))
                                            .rounding(Rounding::same(7.0));
                                            if ui.add_sized([175.0, 32.0], open_btn).clicked() {
                                                open_in_explorer(img);
                                            }

                                            let copy_lbl = if copied_active {
                                                "Path Copied"
                                            } else {
                                                "Copy Path"
                                            };
                                            let copy_btn = egui::Button::new(copy_lbl)
                                                .rounding(Rounding::same(7.0));
                                            if ui.add_sized([130.0, 32.0], copy_btn).clicked() {
                                                ctx.copy_text(img.display().to_string());
                                                self.copied_feedback_until = Some(
                                                    Instant::now()
                                                        + std::time::Duration::from_secs(2),
                                                );
                                            }
                                        });
                                    }

                                    ui.add_space(14.0);
                                    ui.separator();
                                    ui.add_space(10.0);

                                    ui.label(
                                        RichText::new("NEXT STEPS TO FLASH & BOOT")
                                            .font(FontId::proportional(11.0))
                                            .strong()
                                            .color(Color32::from_rgb(96, 165, 250)),
                                    );
                                    ui.add_space(6.0);
                                    ui.label("1. Open Rufus or balenaEtcher on Windows and select the .img file.");
                                    ui.label("2. Flash it to an 8 GB+ USB drive, then reboot and press F12.");
                                    ui.label("3. Boot from USB to run Live or install/update on your SSD.");

                                    ui.add_space(14.0);
                                    let again_btn = egui::Button::new("Build Another Image")
                                        .rounding(Rounding::same(7.0));
                                    if ui.add_sized([180.0, 32.0], again_btn).clicked() {
                                        self.step = Step::Confirm;
                                    }
                                });
                            }

                            Step::Error(err) => {
                                let err_msg = err.clone();
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new("BUILD FAILED")
                                            .font(FontId::proportional(18.0))
                                            .strong()
                                            .color(Color32::from_rgb(248, 113, 113)),
                                    );
                                    ui.add_space(10.0);
                                    egui::Frame::none()
                                        .fill(Color32::from_rgb(35, 18, 22))
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            Color32::from_rgb(127, 29, 29),
                                        ))
                                        .rounding(Rounding::same(8.0))
                                        .inner_margin(Vec2::new(14.0, 10.0))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(&err_msg)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(Color32::from_rgb(254, 202, 202)),
                                            );
                                        });
                                    ui.add_space(14.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(145.0);
                                        let retry_btn = egui::Button::new(
                                            RichText::new("Retry Build")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(37, 99, 235))
                                        .rounding(Rounding::same(8.0));
                                        if ui.add_sized([140.0, 36.0], retry_btn).clicked() {
                                            self.start_build();
                                        }

                                        let copy_lbl = if copied_active {
                                            "Copied"
                                        } else {
                                            "Copy Error"
                                        };
                                        let copy_btn = egui::Button::new(copy_lbl)
                                            .rounding(Rounding::same(8.0));
                                        if ui.add_sized([115.0, 36.0], copy_btn).clicked() {
                                            ctx.copy_text(err_msg);
                                            self.copied_feedback_until = Some(
                                                Instant::now() + std::time::Duration::from_secs(2),
                                            );
                                        }
                                    });
                                });
                            }
                        }
                    });
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([800.0, 620.0])
        .with_min_inner_size([760.0, 580.0]);

    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "gbOS86 Windows Builder",
        options,
        Box::new(|_cc| Ok(Box::new(WinBuilderApp::default()))),
    )
}
