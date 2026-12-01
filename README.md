# gbos86-winbuilder

> **⚠️ Experimental Tool:** This project is under active experimentation. Partition layouts, upstream release URLs, and Windows disk-image assembly routines may change or fail on certain setups. Always verify target drives before flashing and keep backups of important data.

An experimental, **automatic** Windows GUI builder written in Rust (`egui`) that fetches required components, extracts recovery partitions, and assembles bootable **gbOS86** `.img` disk images natively on Windows — **no Linux, WSL, or Docker needed**.

---

## Credits & Upstream Project
* Full credit goes to **[linuxkid473](https://github.com/linuxkid473)** for creating and maintaining **[gbOS86 (`linuxkid473/gbos-x86`)](https://github.com/linuxkid473/gbos-x86)**, along with its custom kernel, patches, scripts, and release assets.
* Inspired by the native Windows builder proposal and design ideas shared by **[RayTrunk](https://github.com/RayTrunk)** in **[Issue #82](https://github.com/linuxkid473/gbos-x86/issues/82)**.

This repository provides a standalone native Windows utility (`gbos86-winbuilder.exe`) that automates the upstream image-building workflow directly on Windows.

---

## Key Features & What It Automates
- **One-Click Automatic Build:** Runs the full download, extraction, and disk-image assembly pipeline through a clean native Windows GUI (`egui`) without manual terminal scripts.
- **No Linux, WSL, or Docker Required:** Replaces the Linux/Docker environment (`build.sh`) with pure Rust file streaming, archive extraction, and raw image construction on Windows.
- **Automatic Upstream Asset Fetching:** Automatically downloads the prebuilt bootloader/kernel (`BOOTX64.EFI`), kernel modules, firmware, and BusyBox assets from `linuxkid473/gbos-x86` GitHub releases.
- **Streaming Recovery Partition Extraction:** Fetches Google's public recovery archive and extracts only the required Android partitions (`system`, `vendor`, `product`, etc.) to minimize disk overhead.
- **Native GPT & `super.img` Assembly:** Packs extracted EROFS partitions into a dynamic `super.img` layout and constructs a bootable raw `.img` disk image (`GBOS` EFI/boot partition + `GBOSSYS` system layout).
- **Resumable Progress Tracking:** Displays live progress across download, extraction, and image-building stages inside the desktop window.

---

## System Requirements
### To Run the Builder (`gbos86-winbuilder.exe`)
* **OS:** Windows 10 or Windows 11 (64-bit)
* **Free Disk Space:** 15–25 GB free on the build drive (for downloading recovery/release files and assembling the `.img`)
* **Network:** Active internet connection to fetch `linuxkid473/gbos-x86` release assets and Google's public recovery archive
* **Graphics:** Standard GPU driver supporting OpenGL 2.0+ (for the GUI window)
* **Runtime (if missing on a fresh Windows install):** [Microsoft Visual C++ Redistributable (x64)](https://aka.ms/vc14/vc_redist.x64.exe)
* **No Linux, WSL, or Docker required**

### Target Hardware (To Boot the Built `.img`)
* **CPU:** 64-bit Intel processor (6th Gen Skylake or newer recommended; experimental AMD support upstream)
* **Storage:** USB flash drive (16 GB or larger) or target partition
* **Firmware:** UEFI with **Secure Boot disabled**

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

## Build from Source
Clone the repository and compile a release binary using Cargo:

```powershell
git clone https://github.com/MrGetAccess/gbos86-winbuilder.git
cd gbos86-winbuilder
cargo build --release
```

The compiled executable will be generated at:
```text
target\release\gbos86-winbuilder.exe
```

(<img width="854" height="679" alt="image" src="https://github.com/user-attachments/assets/d13b9c2d-6993-4e87-a756-e47fc1599110" />)

---

## Project Structure
```text
gbos86-winbuilder/
├── src/
│   ├── main.rs         # egui desktop interface, state management, and automatic build orchestration
│   ├── downloader.rs   # HTTP streaming, progress reporting, and upstream asset/recovery downloads
│   ├── extractor.rs    # Archive/recovery unpacking and Android partition extraction
│   └── image.rs        # super.img packing, GPT partition layout, and raw .img disk image assembly
├── Cargo.toml          # Rust dependencies and package metadata
├── Cargo.lock          # Locked dependency versions
├── LICENSE             # MIT License
└── README.md           # Project documentation
```

---

## Disclaimer & License
- **gbos86-winbuilder** source code is licensed under the **[MIT License](LICENSE)**.
- All upstream **gbOS86** code, kernels, firmware packages, and release binaries belong to **[linuxkid473](https://github.com/linuxkid473/gbos-x86)**.
- Google recovery images and proprietary binaries remain subject to Google's terms of service. This project is an independent community tool and is not affiliated with or endorsed by Google.
