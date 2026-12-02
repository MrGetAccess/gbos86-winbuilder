use anyhow::{bail, Context, Result};
use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Instant;
use zip::{CompressionMethod, ZipArchive};

pub const REQUIRED_PARTITIONS: [&str; 6] = [
    "system_a",
    "vendor_a",
    "product_a",
    "system_ext_a",
    "system_dlkm_a",
    "vendor_dlkm_a",
];

const LP_METADATA_GEOMETRY_MAGIC: u32 = 0x616c4467;
const LP_METADATA_HEADER_MAGIC: u32 = 0x414C5030;
const SECTOR: u64 = 512;
const ALIGN: u64 = 1 << 20;
const BLOCK: u64 = 4096;
const RESERVED: u64 = 4096;
const GEOM_SIZE: u64 = 4096;
const MAX_META: u64 = 65536;
const SLOTS: u64 = 2;

struct PartitionExtent {
    name: String,
    source_offset_bytes: u64,
    size_bytes: u64,
}

struct PlacedPartition {
    name: String,
    source_offset_bytes: u64,
    size_bytes: u64,
    dest_offset_bytes: u64,
    aligned_size_bytes: u64,
}

enum RawStream {
    Stored(io::Take<BufReader<File>>),
    Deflated(DeflateDecoder<io::Take<BufReader<File>>>),
}

impl Read for RawStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            RawStream::Stored(r) => r.read(buf),
            RawStream::Deflated(r) => r.read(buf),
        }
    }
}

fn up(n: u64, a: u64) -> u64 {
    (n + a - 1) / a * a
}

fn name36(s: &str) -> [u8; 36] {
    let mut out = [0u8; 36];
    let bytes = s.as_bytes();
    let len = bytes.len().min(35);
    out[..len].copy_from_slice(&bytes[..len]);
    out
}

pub fn build_super_from_recovery_zip(
    recovery_zip_path: &Path,
    super_out_path: &Path,
    layout_out_path: &Path,
    progress_tx: &Sender<String>,
) -> Result<()> {
    let _ = progress_tx.send("Locating raw Deflate stream inside recovery.zip...".into());

    let (data_start, compressed_size, uncompressed_size, method) = {
        let zip_file = File::open(recovery_zip_path)?;
        let mut archive = ZipArchive::new(zip_file)?;
        let mut target_idx = None;
        let mut c_size = 0u64;
        let mut u_size = 0u64;
        let mut comp = CompressionMethod::Deflated;

        for i in 0..archive.len() {
            let entry = archive.by_index(i)?;
            let name = entry.name().to_lowercase();
            if name.ends_with(".bin") || name.ends_with(".img") {
                target_idx = Some(i);
                c_size = entry.compressed_size();
                u_size = entry.size();
                comp = entry.compression();
                break;
            }
        }
        let idx = target_idx.context("No recovery disk image found inside recovery.zip")?;
        let raw = archive.by_index_raw(idx)?;
        (raw.data_start(), c_size, u_size, comp)
    };

    let _ = progress_tx.send(format!(
        "Stream found at offset {} ({:.2} GB compressed -> {:.2} GB raw)...",
        data_start,
        compressed_size as f64 / 1_073_741_824.0,
        uncompressed_size as f64 / 1_073_741_824.0
    ));

    let mut raw_file = File::open(recovery_zip_path)?;
    raw_file.seek(SeekFrom::Start(data_start))?;
    let buffered = BufReader::with_capacity(8 * 1024 * 1024, raw_file);
    let limited = buffered.take(compressed_size);

    let mut stream = match method {
        CompressionMethod::Stored => RawStream::Stored(limited),
        CompressionMethod::Deflated => RawStream::Deflated(DeflateDecoder::new(limited)),
        other => bail!("Unsupported ZIP compression method: {:?}", other),
    };

    let mut pos: u64 = 0;
    let start_time = Instant::now();

    // 1. Read primary GPT header at LBA 1 (offset 512)
    skip_bytes(&mut stream, &mut pos, 512, start_time, progress_tx)?;
    let mut gpt_hdr = [0u8; 92];
    read_exact_tracked(&mut stream, &mut pos, &mut gpt_hdr)?;
    if &gpt_hdr[0..8] != b"EFI PART" {
        bail!("Invalid GPT header inside decompressed recovery image");
    }

    let entries_lba = u64::from_le_bytes(gpt_hdr[72..80].try_into()?);
    let num_entries = u32::from_le_bytes(gpt_hdr[80..84].try_into()?) as usize;
    let entry_size = u32::from_le_bytes(gpt_hdr[84..88].try_into()?) as usize;

    skip_bytes(&mut stream, &mut pos, entries_lba * 512, start_time, progress_tx)?;
    let mut entry_buf = vec![0u8; entry_size];
    let mut found_super = None;

    for _ in 0..num_entries {
        read_exact_tracked(&mut stream, &mut pos, &mut entry_buf)?;
        let first_lba = u64::from_le_bytes(entry_buf[32..40].try_into()?);
        if first_lba == 0 {
            continue;
        }
        let name_u16: Vec<u16> = entry_buf[56..128]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&c| c != 0)
            .collect();
        let name = String::from_utf16_lossy(&name_u16);
        if name == "super" {
            found_super = Some(first_lba * 512);
            break;
        }
    }

    let super_off = found_super.context("Could not find 'super' partition in recovery GPT")?;
    let _ = progress_tx.send(format!(
        "Found 'super' partition at {:.2} GB...",
        super_off as f64 / 1_073_741_824.0
    ));

    // 2. Read LpMetadataGeometry at super_off + 4096
    skip_bytes(&mut stream, &mut pos, super_off + 4096, start_time, progress_tx)?;
    let mut geom = [0u8; 52];
    read_exact_tracked(&mut stream, &mut pos, &mut geom)?;
    let magic = u32::from_le_bytes(geom[0..4].try_into()?);
    if magic != LP_METADATA_GEOMETRY_MAGIC {
        bail!("Invalid LpMetadataGeometry magic: {:#x}", magic);
    }

    // 3. Read LpMetadataHeader at super_off + 12288
    let hdr_offset = super_off + 4096 * 3;
    skip_bytes(&mut stream, &mut pos, hdr_offset, start_time, progress_tx)?;
    let mut hdr = [0u8; 128];
    read_exact_tracked(&mut stream, &mut pos, &mut hdr)?;
    let hdr_magic = u32::from_le_bytes(hdr[0..4].try_into()?);
    if hdr_magic != LP_METADATA_HEADER_MAGIC {
        bail!("Invalid LpMetadataHeader magic: {:#x}", hdr_magic);
    }

    let hdr_size = u32::from_le_bytes(hdr[8..12].try_into()?) as u64;
    let tables_size = u32::from_le_bytes(hdr[44..48].try_into()?) as usize;

    let part_off = u32::from_le_bytes(hdr[80..84].try_into()?) as usize;
    let part_num = u32::from_le_bytes(hdr[84..88].try_into()?) as usize;
    let part_ent_sz = u32::from_le_bytes(hdr[88..92].try_into()?) as usize;

    let ext_off = u32::from_le_bytes(hdr[92..96].try_into()?) as usize;
    let ext_ent_sz = u32::from_le_bytes(hdr[100..104].try_into()?) as usize;

    skip_bytes(&mut stream, &mut pos, hdr_offset + hdr_size, start_time, progress_tx)?;
    let mut tables = vec![0u8; tables_size];
    read_exact_tracked(&mut stream, &mut pos, &mut tables)?;

    let mut extents = Vec::new();
    for target_name in REQUIRED_PARTITIONS {
        for i in 0..part_num {
            let p_base = part_off + i * part_ent_sz;
            let raw_name = &tables[p_base..p_base + 36];
            let name_len = raw_name.iter().position(|&b| b == 0).unwrap_or(36);
            let name = std::str::from_utf8(&raw_name[..name_len])?;

            if name == target_name {
                let first_ext = u32::from_le_bytes(tables[p_base + 40..p_base + 44].try_into()?) as usize;
                let num_exts = u32::from_le_bytes(tables[p_base + 44..p_base + 48].try_into()?) as usize;

                for e in 0..num_exts {
                    let e_base = ext_off + (first_ext + e) * ext_ent_sz;
                    let num_sectors = u64::from_le_bytes(tables[e_base..e_base + 8].try_into()?);
                    let target_type = u32::from_le_bytes(tables[e_base + 8..e_base + 12].try_into()?);
                    let target_data = u64::from_le_bytes(tables[e_base + 12..e_base + 20].try_into()?);

                    if target_type == 0 {
                        extents.push(PartitionExtent {
                            name: name.to_string(),
                            source_offset_bytes: super_off + target_data * SECTOR,
                            size_bytes: num_sectors * SECTOR,
                        });
                    }
                }
            }
        }
    }

    if extents.is_empty() {
        bail!("No target partitions found inside super metadata");
    }

    // 4. Plan exact liblp v10.0 layout matching usb/make_super.py
    let meta_end = RESERVED + (GEOM_SIZE + MAX_META * SLOTS) * 2;
    let first_logical = up(meta_end, ALIGN);
    let mut cur = first_logical;
    let mut placed = Vec::with_capacity(extents.len());

    for ext in &extents {
        let size_al = up(ext.size_bytes, BLOCK);
        placed.push(PlacedPartition {
            name: ext.name.clone(),
            source_offset_bytes: ext.source_offset_bytes,
            size_bytes: ext.size_bytes,
            dest_offset_bytes: cur,
            aligned_size_bytes: size_al,
        });
        cur = up(cur + size_al, ALIGN);
    }
    let total_super_bytes = up(cur + ALIGN, ALIGN);

    let _ = progress_tx.send(format!(
        "Parsed {} partition extents (total super.img = {:.2} GB). Writing metadata...",
        placed.len(),
        total_super_bytes as f64 / 1_073_741_824.0
    ));

    if total_super_bytes >= 4 * 1024 * 1024 * 1024 {
        bail!("super.img exceeded 4 GiB FAT32 file size limit");
    }

    // Build liblp tables
    let mut ptab = Vec::with_capacity(52 * placed.len());
    let mut etab = Vec::with_capacity(24 * placed.len());
    for (i, p) in placed.iter().enumerate() {
        ptab.extend_from_slice(&name36(&p.name));
        ptab.extend_from_slice(&1u32.to_le_bytes());
        ptab.extend_from_slice(&(i as u32).to_le_bytes());
        ptab.extend_from_slice(&1u32.to_le_bytes());
        ptab.extend_from_slice(&1u32.to_le_bytes());

        etab.extend_from_slice(&(p.aligned_size_bytes / SECTOR).to_le_bytes());
        etab.extend_from_slice(&0u32.to_le_bytes());
        etab.extend_from_slice(&(p.dest_offset_bytes / SECTOR).to_le_bytes());
        etab.extend_from_slice(&0u32.to_le_bytes());
    }

    let mut gtab = Vec::with_capacity(96);
    for gname in ["default", "google_dynamic_partitions_a"] {
        gtab.extend_from_slice(&name36(gname));
        gtab.extend_from_slice(&0u32.to_le_bytes());
        gtab.extend_from_slice(&0u64.to_le_bytes());
    }

    let mut btab = Vec::with_capacity(64);
    btab.extend_from_slice(&(first_logical / SECTOR).to_le_bytes());
    btab.extend_from_slice(&(ALIGN as u32).to_le_bytes());
    btab.extend_from_slice(&0u32.to_le_bytes());
    btab.extend_from_slice(&total_super_bytes.to_le_bytes());
    btab.extend_from_slice(&name36("super"));
    btab.extend_from_slice(&0u32.to_le_bytes());

    let mut liblp_tables = Vec::new();
    liblp_tables.extend_from_slice(&ptab);
    liblp_tables.extend_from_slice(&etab);
    liblp_tables.extend_from_slice(&gtab);
    liblp_tables.extend_from_slice(&btab);

    let tables_sha256: [u8; 32] = Sha256::digest(&liblp_tables).into();

    let build_header = |ck: &[u8; 32]| -> [u8; 128] {
        let mut h = [0u8; 128];
        h[0..4].copy_from_slice(&LP_METADATA_HEADER_MAGIC.to_le_bytes());
        h[4..6].copy_from_slice(&10u16.to_le_bytes());
        h[6..8].copy_from_slice(&0u16.to_le_bytes());
        h[8..12].copy_from_slice(&128u32.to_le_bytes());
        h[12..44].copy_from_slice(ck);
        h[44..48].copy_from_slice(&(liblp_tables.len() as u32).to_le_bytes());
        h[48..80].copy_from_slice(&tables_sha256);

        let mut offset = 0u32;
        let descs = [
            (ptab.len() as u32, 52u32),
            (etab.len() as u32, 24u32),
            (gtab.len() as u32, 48u32),
            (btab.len() as u32, 64u32),
        ];
        for (idx, (tlen, esz)) in descs.iter().enumerate() {
            let base = 80 + idx * 12;
            h[base..base + 4].copy_from_slice(&offset.to_le_bytes());
            h[base + 4..base + 8].copy_from_slice(&(tlen / esz).to_le_bytes());
            h[base + 8..base + 12].copy_from_slice(&esz.to_le_bytes());
            offset += tlen;
        }
        h
    };

    let zero_hdr = build_header(&[0u8; 32]);
    let hdr_sha256: [u8; 32] = Sha256::digest(&zero_hdr).into();
    let final_hdr = build_header(&hdr_sha256);

    let mut meta_blob = Vec::with_capacity(128 + liblp_tables.len());
    meta_blob.extend_from_slice(&final_hdr);
    meta_blob.extend_from_slice(&liblp_tables);

    let build_geom = |ck: &[u8; 32]| -> [u8; 52] {
        let mut g = [0u8; 52];
        g[0..4].copy_from_slice(&LP_METADATA_GEOMETRY_MAGIC.to_le_bytes());
        g[4..8].copy_from_slice(&52u32.to_le_bytes());
        g[8..40].copy_from_slice(ck);
        g[40..44].copy_from_slice(&(MAX_META as u32).to_le_bytes());
        g[44..48].copy_from_slice(&(SLOTS as u32).to_le_bytes());
        g[48..52].copy_from_slice(&(BLOCK as u32).to_le_bytes());
        g
    };

    let zero_geom = build_geom(&[0u8; 32]);
    let geom_sha256: [u8; 32] = Sha256::digest(&zero_geom).into();
    let final_geom = build_geom(&geom_sha256);

    // 5. Write super.layout (Unix LF) and spawn sequential writer thread
    let mut layout_file = File::create(layout_out_path)?;
    for p in &placed {
        write!(
            layout_file,
            "{} {} {}\n",
            p.name,
            p.dest_offset_bytes / SECTOR,
            p.aligned_size_bytes / SECTOR
        )?;
    }
    layout_file.flush()?;

    // Sort by source_offset_bytes so we read recovery.zip strictly forward
    placed.sort_by_key(|p| p.source_offset_bytes);

    let (write_tx, write_rx) = mpsc::sync_channel::<(u64, Vec<u8>)>(8);
    let super_path_clone = super_out_path.to_path_buf();

    let writer_handle = thread::spawn(move || -> Result<()> {
        let mut out = File::create(&super_path_clone)?;

        for g_off in [RESERVED, RESERVED + GEOM_SIZE] {
            out.seek(SeekFrom::Start(g_off))?;
            out.write_all(&final_geom)?;
        }

        let meta_base = RESERVED + GEOM_SIZE * 2;
        for i in 0..(SLOTS * 2) {
            out.seek(SeekFrom::Start(meta_base + i * MAX_META))?;
            out.write_all(&meta_blob)?;
        }

        while let Ok((offset, chunk)) = write_rx.recv() {
            out.seek(SeekFrom::Start(offset))?;
            out.write_all(&chunk)?;
        }

        out.seek(SeekFrom::Start(total_super_bytes - 1))?;
        out.write_all(&[0u8])?;
        out.flush()?;
        Ok(())
    });

    for p in placed {
        let _ = progress_tx.send(format!(
            "Seeking to {} at {:.2} GB...",
            p.name,
            p.source_offset_bytes as f64 / 1_073_741_824.0
        ));
        skip_bytes(&mut stream, &mut pos, p.source_offset_bytes, start_time, progress_tx)?;

        let _ = progress_tx.send(format!(
            "Streaming {} ({:.1} MB)...",
            p.name,
            p.size_bytes as f64 / 1_048_576.0
        ));

        let mut remaining = p.size_bytes;
        let mut cur_dst = p.dest_offset_bytes;
        while remaining > 0 {
            let to_read = remaining.min(4 * 1024 * 1024) as usize;
            let mut chunk = vec![0u8; to_read];
            read_exact_tracked(&mut stream, &mut pos, &mut chunk)?;
            write_tx
                .send((cur_dst, chunk))
                .map_err(|_| anyhow::anyhow!("Disk writer thread exited unexpectedly"))?;
            cur_dst += to_read as u64;
            remaining -= to_read as u64;
        }
    }

    drop(write_tx);
    writer_handle
        .join()
        .map_err(|_| anyhow::anyhow!("Disk writer thread panicked"))??;

    Ok(())
}

fn read_exact_tracked<R: Read>(reader: &mut R, pos: &mut u64, buf: &mut [u8]) -> io::Result<()> {
    reader.read_exact(buf)?;
    *pos += buf.len() as u64;
    Ok(())
}

fn skip_bytes<R: Read>(
    reader: &mut R,
    pos: &mut u64,
    target_pos: u64,
    start_time: Instant,
    progress_tx: &Sender<String>,
) -> Result<()> {
    if target_pos < *pos {
        bail!("Stream seek backwards requested ({} < {})", target_pos, *pos);
    }
    let mut to_skip = target_pos - *pos;
    let mut sink = vec![0u8; 8 * 1024 * 1024];
    let mut last_report_100mb = *pos / (100 * 1024 * 1024);

    while to_skip > 0 {
        let chunk = to_skip.min(sink.len() as u64) as usize;
        let n = reader.read(&mut sink[..chunk])?;
        if n == 0 {
            bail!("Unexpected EOF inside recovery image at {} bytes", *pos);
        }
        *pos += n as u64;
        to_skip -= n as u64;

        let current_100mb = *pos / (100 * 1024 * 1024);
        if current_100mb > last_report_100mb {
            last_report_100mb = current_100mb;
            let elapsed = start_time.elapsed().as_secs_f64().max(0.1);
            let mb_per_sec = (*pos as f64 / 1_048_576.0) / elapsed;
            let _ = progress_tx.send(format!(
                "Scanning recovery image: {:.2} GB ({:.0} MB/s)...",
                *pos as f64 / 1_073_741_824.0,
                mb_per_sec
            ));
        }
    }
    Ok(())
}
