#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod downloader;
mod extractor;
mod image;
mod ui;

use anyhow::{bail, Context, Result};
use chrono::Local;
use downloader::{download_and_verify, DownloadSpec};
use reqwest::blocking::Client;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use zip::ZipArchive;

#[derive(PartialEq)]
pub enum Step {
    Confirm,
    Building,
    Done,
    Error(String),
}

pub enum BuildMsg {
    Progress(String),
    Completed(PathBuf),
    Failed(String),
}

pub struct WinBuilderApp {
    pub step: Step,
    pub output_dir: PathBuf,
    pub status_log: Vec<String>,
    pub current_status: String,
    pub current_step_num: usize,
    pub rx: Option<Receiver<BuildMsg>>,
    pub finished_image: Option<PathBuf>,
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
            rx: None,
            finished_image: None,
        }
    }
}

impl WinBuilderApp {
    pub fn start_build(&mut self) {
        self.step = Step::Building;
        self.status_log.clear();
        self.current_status = "Initializing build environment...".into();
        self.current_step_num = 1;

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
                    .user_agent("gbos86-winbuilder/0.1")
                    .build()?;

                let cache_dir = out_dir.join("gbos86-cache");
                let dl_dir = cache_dir.join("dl");
                fs::create_dir_all(&dl_dir)?;

                // Step 1: Pull fresh upstream repo and apply custom overlay
                let _ = prog_tx.send("[Step 1/7] Pulling latest gbOS86 repository from GitHub...".into());
                let repo_root = find_or_download_repo(&client, &dl_dir, &cache_dir, &prog_tx)?;
                let usb_stage = cache_dir.join("usb_stage");
                if usb_stage.exists() {
                    let _ = fs::remove_dir_all(&usb_stage);
                }
                copy_dir_all(&repo_root.join("usb"), &usb_stage)?;
                apply_custom_overlay(&usb_stage, &prog_tx)?;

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
                    "https://github.com/linuxkid473/gbos-x86/releases/download/v43/gbos86-modules-6.18.21-gbos-whl-r7.tar.xz",
                    "4da2ab0299d308fcef6e4ec899c6b4c27fd15612ac32b3253ac118b9a673f054",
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

                let (upd_url, upd_sha) = resolve_sh_asset(
                    &vars,
                    "REL_UPD",
                    "UPD",
                    "UPD_SHA",
                    "https://github.com/linuxkid473/gbos-x86/releases/download/updater-r1/gbos86-updater-2.0.apk",
                    "8c5b37d921031300b92648671ca81f43eddb7a67fb395fc2c37ffc7ec235ecd8",
                );

                // Step 2: Google Recovery Image
                let _ = prog_tx.send("[Step 2/7] Checking Google Recovery Image (7.7 GB)...".into());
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

                let upd_spec = DownloadSpec {
                    name: "gbOS86 Updater APK",
                    url: Box::leak(upd_url.into_boxed_str()),
                    expected_sha256: Box::leak(upd_sha.into_boxed_str()),
                    filename: "gbos86-updater.apk",
                };
                let upd_apk = download_and_verify(&client, &upd_spec, &dl_dir, &prog_tx)?;

                // Step 4: Unpack archives
                let _ = prog_tx.send("[Step 4/7] Unpacking modules, firmware, SwiftShader & busybox...".into());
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
                fs::copy(&upd_apk, usb_stage.join("gbos86-updater.apk"))?;

                let busybox_bin = cache_dir.join("busybox");
                extract_busybox_from_deb(&busybox_deb, &busybox_bin)?;

                // Step 5: Stream 6 partitions into super.img and generate super.layout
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

pub fn find_overlay_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            let cand = ancestor.join("overlay");
            if cand.is_dir() {
                return Some(cand);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            let cand = ancestor.join("overlay");
            if cand.is_dir() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn check_overlay_status() -> (bool, String) {
    let Some(overlay) = find_overlay_dir() else {
        return (false, "overlay/ folder not found".into());
    };
    let ucode_rel = Path::new("firmware").join("iwlwifi-Qu-c0-jf-b0-77.ucode");
    let has_houdini = overlay.join("patched").join("libhoudini.so").is_file();
    let has_hook = overlay.join("hook.sh").is_file();
    let has_ucode = overlay.join(&ucode_rel).is_file();

    let surface_dir = overlay.join("surface");
    let has_surface_bins = surface_dir.join("iptsd").is_file()
        && surface_dir.join("iptsd-check-device").is_file();

    if has_houdini && has_hook && has_ucode {
        if has_surface_bins {
            (
                true,
                "Overlay Ready: libhoudini.so + hook.sh + iwlwifi ucode + Surface iptsd".into(),
            )
        } else {
            (
                true,
                "Overlay Ready: libhoudini.so + hook.sh + firmware/iwlwifi ucode".into(),
            )
        }
    } else {
        let mut missing = Vec::new();
        if !has_houdini {
            missing.push("patched/libhoudini.so");
        }
        if !has_hook {
            missing.push("hook.sh");
        }
        if !has_ucode {
            missing.push("firmware/iwlwifi-Qu-c0-jf-b0-77.ucode");
        }
        (false, format!("Missing in overlay/: {}", missing.join(", ")))
    }
}

fn apply_custom_overlay(usb_stage: &Path, prog_tx: &mpsc::Sender<String>) -> Result<()> {
    let overlay = find_overlay_dir().context(
        "Missing 'overlay' folder (expected overlay/patched/libhoudini.so, overlay/hook.sh, and overlay/firmware/iwlwifi-Qu-c0-jf-b0-77.ucode)",
    )?;

    let src_houdini = overlay.join("patched").join("libhoudini.so");
    if !src_houdini.is_file() {
        bail!("Missing {}", src_houdini.display());
    }
    let dst_patched_dir = usb_stage.join("patched");
    fs::create_dir_all(&dst_patched_dir)?;
    fs::copy(&src_houdini, dst_patched_dir.join("libhoudini.so"))?;

    let src_hook = overlay.join("hook.sh");
    if !src_hook.is_file() {
        bail!("Missing {}", src_hook.display());
    }
    let hook_text = fs::read_to_string(&src_hook)?.replace("\r\n", "\n");
    fs::write(usb_stage.join("hook.sh"), hook_text)?;

    let ucode_name = "iwlwifi-Qu-c0-jf-b0-77.ucode";
    let src_ucode = overlay.join("firmware").join(ucode_name);
    if !src_ucode.is_file() {
        bail!("Missing {}", src_ucode.display());
    }
    let dst_firmware_dir = usb_stage.join("firmware");
    fs::create_dir_all(&dst_firmware_dir)?;
    fs::copy(&src_ucode, dst_firmware_dir.join(ucode_name))?;

    let _ = prog_tx.send(
        "Applied custom overlay: patched/libhoudini.so, hook.sh & firmware/iwlwifi-Qu-c0-jf-b0-77.ucode"
            .into(),
    );

    // Optional Surface Pro 7 touchscreen support (iptsd binaries + 045E:099F ID patch)
    let src_surface = overlay.join("surface");
    let dst_surface = usb_stage.join("surface");
    if src_surface.is_dir() {
        fs::create_dir_all(&dst_surface)?;
        let mut copied_bins = Vec::new();
        for bin in ["iptsd", "iptsd-check-device"] {
            let src_bin = src_surface.join(bin);
            if src_bin.is_file() {
                fs::copy(&src_bin, dst_surface.join(bin))?;
                copied_bins.push(bin);
            }
        }
        if !copied_bins.is_empty() {
            let _ = prog_tx.send(format!(
                "Applied Surface overlay: {}",
                copied_bins.join(", ")
            ));
        }
    }

    // Ensure Surface Pro 7 touchscreen ID (045E:099F) is listed in iptsd-run.sh
    let iptsd_script = dst_surface.join("iptsd-run.sh");
    if iptsd_script.is_file() {
        let mut text = fs::read_to_string(&iptsd_script)?.replace("\r\n", "\n");
        if !text.contains("045E:099F") && !text.contains("045e:099f") {
            let updated = text
                .replace("045E:09AF", "045E:09AF 045E:099F")
                .replace("045e:09af", "045e:09af 045e:099f");
            if updated != text {
                text = updated;
                fs::write(&iptsd_script, text)?;
                let _ = prog_tx.send(
                    "Patched iptsd-run.sh with Surface Pro 7 touchscreen ID (045E:099F)".into(),
                );
            } else {
                let _ = prog_tx.send(
                    "Note: Could not auto-patch 045E:099F into iptsd-run.sh (anchor ID 045E:09AF not found)".into(),
                );
            }
        }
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
    let zip_cache = dl_dir.join("gbos-x86-main.zip");
    if zip_cache.exists() {
        let _ = fs::remove_file(&zip_cache);
    }

    let repo_spec = DownloadSpec {
        name: "Upstream gbOS86 (linuxkid473/gbos-x86)",
        url: "https://github.com/linuxkid473/gbos-x86/archive/refs/heads/main.zip",
        expected_sha256: "",
        filename: "gbos-x86-main.zip",
    };
    let repo_zip = download_and_verify(client, &repo_spec, dl_dir, prog_tx)?;
    let _ = prog_tx.send("Extracting upstream repository files...".into());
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

fn main() -> eframe::Result<()> {
    ui::run_app()
}
