# gbos86-winbuilder

An experimental, **automatic** Windows GUI builder written in Rust (`egui`) that fetches required components, extracts recovery partitions, and assembles bootable **gbOS86** `.img` disk images natively on Windows — **no Linux, WSL, or Docker needed**.

---

## Credits & Upstream Project
- Full credit goes to **[linuxkid473](https://github.com/linuxkid473)** for creating and maintaining **[gbOS86 (`linuxkid473/gbos-x86`)](https://github.com/linuxkid473/gbos-x86)**, along with its custom kernel, patches, scripts, and release assets.
- Inspired by the native Windows builder proposal and design ideas shared by **[RayTrunk](https://github.com/RayTrunk)** in **[Issue #82](https://github.com/linuxkid473/gbos-x86/issues/82)**.
- Experimental Android 17 `libhoudini` vendor-gate patching powered by **[SGNight](https://github.com/SGNight)**'s **[`libnb`](https://github.com/SGNight/libnb)**.

This repository provides a standalone native Windows utility (`gbos86-winbuilder.exe`) that automates the upstream image-building workflow directly on Windows.

---

## Key Features & What It Automates
- **One-Click Automatic Build:** Runs the full download, extraction, and disk-image assembly pipeline through a clean native Windows GUI (`egui`) without manual terminal scripts.
- **No Linux, WSL, or Docker Required:** Replaces the Linux/Docker environment (`build.sh`) with pure Rust file streaming, archive extraction, and raw image construction on Windows.
- **Automatic Upstream Asset Fetching:** Automatically downloads the prebuilt bootloader/kernel (`BOOTX64.EFI`), kernel modules, firmware, and BusyBox assets from `linuxkid473/gbos-x86` GitHub releases.
- **Streaming Recovery Partition Extraction:** Fetches Google's public recovery archive and extracts only the required Android partitions (`system`, `vendor`, `product`, etc.) to minimize disk overhead.
- **Native GPT & `super.img` Assembly:** Packs extracted EROFS partitions into a dynamic `super.img` layout and constructs a bootable raw `.img` disk image (`GBOS` EFI/boot partition + `GBOSSYS` system layout).
- **Patched Android 17 `libhoudini` Staging (Experimental):** Pulls from [`MrGetAccess/gbos-x86_fork`](https://github.com/MrGetAccess/gbos-x86_fork) to bundle patched `libhoudini.so` (`17.0.0_z.39885.g`) and `usb/hook.sh` into the image—applying [@SGNight](https://github.com/SGNight)'s [`libnb`](https://github.com/SGNight/libnb) 4-byte vendor-gate patch at boot so Houdini initializes properly and fixes **"App isn't responding"** in ARM64 games without manually editing `super.img`. *(Tip: Android 17 Houdini only runs **64-bit `arm64-v8a`** APKs; if a game still freezes, verify the `arm64-v8a` APK is installed or switch HWUI to OpenGL via `setprop debug.hwui.renderer opengl` in the root terminal.)*
- **Resumable Progress Tracking:** Displays live progress across download, extraction, and image-building stages inside the desktop window.

---
## Games Tested After Patch Check

The following ARM64 games were tested on **gbOS86** (Intel Core i3-1005G1, Intel UHD Graphics, 8 GB RAM) after applying the 3-byte `libhoudini` native bridge patch:

| Game | Architecture | Status | Notes |
| :--- | :--- | :--- | :--- |
| **Mobile Legends: Bang Bang** | ARM64 | Working |
| **Asphalt** | ARM64 | Working | Runs smoothly with Intel UHD hardware acceleration; controls responsive. |
| **Free Fire** | ARM64 | Working | Passes initial loading screen without crashing; playable frame rates. |

### Verification Checklist
* **Patch active at boot:** Confirmed `libhoudini` bind-mount applied cleanly in `hook.sh` logs.
* **Native bridge translation:** ARM64-only libraries load and execute without hanging on splash screens.

# Disclaimer: Varies based on hardware compatibilities.

<img width="200" height="150" alt="Screenshot_20261202-184200" src="https://github.com/user-attachments/assets/5334999e-7590-4804-8a05-c098af7708e7" />
<img width="200" height="150" alt="Screenshot_20261202-185248" src="https://github.com/user-attachments/assets/4ec10854-ac9c-4866-b7cf-2de09486b317" />
<img width="200" height=150" alt="Screenshot_20261202-190452" src="https://github.com/user-attachments/assets/badce709-a86e-4c26-ab93-f819d0c01b2c" />
<img width="200" height="150" alt="Screenshot_20261202-190604" src="https://github.com/user-attachments/assets/c3009b46-0322-42e0-b8a7-c693ac68c5b5" />

## System Requirements
### To Run the Builder (`gbos86-winbuilder.exe`)
- **OS:** Windows 10 or Windows 11 (64-bit)
- **Free Disk Space:** 15–25 GB free on the build drive (for downloading recovery/release files and assembling the `.img`)
- **Network:** Active internet connection to fetch `linuxkid473/gbos-x86` release assets and Google's public recovery archive
- **Graphics:** Standard GPU driver supporting OpenGL 2.0+ (for the GUI window)
- **Runtime (if missing on a fresh Windows install):** [Microsoft Visual C++ Redistributable (x64)](https://aka.ms/vc14/vc_redist.x64.exe)
- **No Linux, WSL, or Docker required**

### Target Hardware (To Boot the Built `.img`)
- **CPU:** 64-bit Intel processor (6th Gen Skylake or newer recommended; experimental AMD support upstream)
- **Storage:** USB flash drive (16 GB or larger) or target partition
- **Firmware:** UEFI with **Secure Boot disabled**

### To Build from Source
- Windows 10 or Windows 11 (64-bit)
- [Rust toolchain](https://rustup.rs/) (`rustup` / `cargo`)
- Visual Studio C++ Build Tools (MSVC)

---

## Quick Start (Download & Run)
1. Go to the **[Releases](../../releases)** page and download the latest **`gbos86-winbuilder.exe`**.
2. Place `gbos86-winbuilder.exe` inside a dedicated folder on a drive with at least **15–20 GB of free space** (e.g., `D:\gbos86-builder\`).
3. Double-click **`gbos86-winbuilder.exe`** to launch the GUI builder.
4. Start the automatic build and wait for the tool to download assets, extract partitions, and generate the final `.img` file.
5. Flash the generated `.img` file to a USB drive using **[Rufus](https://rufus.ie/)** or **[balenaEtcher](https://etcher.balena.io/)**.
6. Reboot your target PC, disable **Secure Boot** in UEFI/BIOS settings, and boot from the USB drive.

---

<img width="400" alt="image" src="https://github.com/user-attachments/assets/319470df-273b-488c-9a15-128071b1dc90" />       <img width="400" alt="image" src="https://github.com/user-attachments/assets/f2f9852a-b6f8-4d0b-b08e-edfd5b061855" />


## Build from Source
Clone the repository and compile a release binary using Cargo:

```powershell
git clone https://github.com/MrGetAccess/gbos86-winbuilder.git
cd gbos86-winbuilder
cargo build --release
