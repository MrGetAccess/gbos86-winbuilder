use anyhow::Result;
use fatfs::{format_volume, FileSystem, FormatVolumeOptions, FsOptions};
use fscommon::{BufStream, StreamSlice};
use gpt::disk::LogicalBlockSize;
use gpt::mbr::ProtectiveMBR;
use gpt::partition_types;
use gpt::GptConfig;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::mpsc::Sender;

const SECTOR_SIZE: u64 = 512;
const P1_START_LBA: u64 = 2048;
const P1_SECTORS: u64 = 256 * 1024 * 1024 / SECTOR_SIZE;
const P2_START_LBA: u64 = P1_START_LBA + P1_SECTORS;
const P2_SECTORS: u64 = 6 * 1024 * 1024 * 1024 / SECTOR_SIZE;
const TOTAL_SECTORS: u64 = P2_START_LBA + P2_SECTORS + 2048;

pub fn create_standard_image(
    out_img_path: &Path,
    bootx64_efi: &Path,
    super_img: &Path,
    super_layout: &Path,
    repo_usb_dir: &Path,
    busybox_bin: &Path,
    progress_tx: &Sender<String>,
) -> Result<()> {
    let _ = progress_tx.send("Allocating GPT disk image...".into());
    let total_bytes = TOTAL_SECTORS * SECTOR_SIZE;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(out_img_path)?;
    file.set_len(total_bytes)?;

    let mbr = ProtectiveMBR::with_lb_size((TOTAL_SECTORS - 1) as u32);
    mbr.overwrite_lba0(&mut file)?;

    let mut disk = GptConfig::new()
        .writable(true)
        .initialized(false)
        .logical_block_size(LogicalBlockSize::Lb512)
        .create_from_device(Box::new(file), None)?;

    disk.update_partitions(std::collections::BTreeMap::new())?;

    disk.add_partition(
        "EFI",
        P1_SECTORS * SECTOR_SIZE,
        partition_types::EFI,
        0,
        Some(2048),
    )?;

    disk.add_partition(
        "GBOS",
        P2_SECTORS * SECTOR_SIZE,
        partition_types::BASIC,
        0,
        Some(2048),
    )?;

    let mut raw_img = disk.write()?;
    let mut copy_buf = vec![0u8; 8 * 1024 * 1024];

    // Format and populate Partition 1 (EFI)
    let _ = progress_tx.send("Formatting EFI partition (FAT32)...".into());
    {
        let p1_offset = P1_START_LBA * SECTOR_SIZE;
        let p1_len = P1_SECTORS * SECTOR_SIZE;
        let p1_slice = StreamSlice::new(&mut raw_img, p1_offset, p1_offset + p1_len)?;
        let mut p1_buf = BufStream::new(p1_slice);

        format_volume(
            &mut p1_buf,
            FormatVolumeOptions::new().volume_label(*b"EFI        "),
        )?;

        let fs = FileSystem::new(p1_buf, FsOptions::new())?;
        let root = fs.root_dir();
        let efi_dir = root.create_dir("EFI")?;
        let boot_dir = efi_dir.create_dir("BOOT")?;

        let mut dest_efi = boot_dir.create_file("BOOTX64.EFI")?;
        copy_host_file(bootx64_efi, &mut dest_efi, &mut copy_buf)?;
    }

    // Format and populate Partition 2 (GBOS)
    let _ = progress_tx.send("Formatting GBOS partition and copying system files...".into());
    {
        let p2_offset = P2_START_LBA * SECTOR_SIZE;
        let p2_len = P2_SECTORS * SECTOR_SIZE;
        let p2_slice = StreamSlice::new(&mut raw_img, p2_offset, p2_offset + p2_len)?;
        let mut p2_buf = BufStream::new(p2_slice);

        format_volume(
            &mut p2_buf,
            FormatVolumeOptions::new().volume_label(*b"GBOS       "),
        )?;

        let fs = FileSystem::new(p2_buf, FsOptions::new())?;
        let root = fs.root_dir();
        let gbos_dir = root.create_dir("gbos")?;

        let _ = progress_tx.send("Writing super.img and super.layout into GBOS partition...".into());
        let mut dest_super = gbos_dir.create_file("super.img")?;
        copy_host_file(super_img, &mut dest_super, &mut copy_buf)?;

        let mut dest_layout = gbos_dir.create_file("super.layout")?;
        copy_host_file(super_layout, &mut dest_layout, &mut copy_buf)?;

        let mut dest_bb = gbos_dir.create_file("busybox")?;
        copy_host_file(busybox_bin, &mut dest_bb, &mut copy_buf)?;

        let _ = progress_tx.send("Copying modules, firmware, and boot scripts...".into());
        copy_host_dir_to_fat(repo_usb_dir, &gbos_dir, &mut copy_buf)?;
    }

    raw_img.flush()?;
    Ok(())
}

fn copy_host_dir_to_fat<'a, IO: fatfs::ReadWriteSeek>(
    src_dir: &Path,
    fat_dir: &fatfs::Dir<'a, IO>,
    buf: &mut [u8],
) -> io::Result<()> {
    for entry in fs::read_dir(src_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "out" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let sub_fat_dir = fat_dir.create_dir(&name)?;
            copy_host_dir_to_fat(&path, &sub_fat_dir, buf)?;
        } else {
            let mut dst_file = fat_dir.create_file(&name)?;
            copy_host_file(&path, &mut dst_file, buf)?;
        }
    }
    Ok(())
}

fn copy_host_file<W: Write>(src_path: &Path, dst: &mut W, buf: &mut [u8]) -> io::Result<()> {
    let mut src = File::open(src_path)?;
    loop {
        let n = src.read(buf)?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n])?;
    }
    Ok(())
}
