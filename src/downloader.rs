use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use reqwest::header::{CONTENT_LENGTH, RANGE};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::Sender;

pub struct DownloadSpec {
    pub name: &'static str,
    pub url: &'static str,
    pub expected_sha256: &'static str,
    pub filename: &'static str,
}

pub fn download_and_verify(
    client: &Client,
    spec: &DownloadSpec,
    cache_dir: &Path,
    progress_tx: &Sender<String>,
) -> Result<std::path::PathBuf> {
    fs::create_dir_all(cache_dir)?;
    let part_path = cache_dir.join(format!("{}.part", spec.filename));
    let final_path = cache_dir.join(spec.filename);

    if final_path.exists() {
        let _ = progress_tx.send(format!("Verifying cached {}...", spec.name));
        if verify_sha256(&final_path, spec.expected_sha256)? {
            return Ok(final_path);
        }
        fs::remove_file(&final_path)?;
    }

    let mut existing_len = if part_path.exists() {
        part_path.metadata()?.len()
    } else {
        0
    };

    let mut req = client.get(spec.url);
    if existing_len > 0 {
        req = req.header(RANGE, format!("bytes={}-", existing_len));
    }

    let mut resp = req
        .send()
        .with_context(|| format!("Failed to request {}", spec.url))?;

    let status = resp.status();
    if status.as_u16() == 416 {
        // Range not satisfiable; file may already be complete
        existing_len = 0;
        resp = client.get(spec.url).send()?;
    } else if !status.is_success() {
        bail!("HTTP error {} downloading {}", status, spec.url);
    }

    let append = status.as_u16() == 206 && existing_len > 0;
    let total_size = resp
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .map(|len| if append { len + existing_len } else { len })
        .unwrap_or(0);

    let mut file = if append {
        OpenOptions::new().append(true).open(&part_path)?
    } else {
        existing_len = 0;
        File::create(&part_path)?
    };

    let mut downloaded = existing_len;
    let mut buf = vec![0u8; 256 * 1024]; // 256 KiB buffer
    let mut last_pct = 101;

    loop {
        let n = resp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        downloaded += n as u64;

        if total_size > 0 {
            let pct = ((downloaded * 100) / total_size) as u8;
            if pct != last_pct {
                last_pct = pct;
                let _ = progress_tx.send(format!(
                    "Downloading {}: {}% ({:.1} / {:.1} MB)",
                    spec.name,
                    pct,
                    downloaded as f64 / 1_048_576.0,
                    total_size as f64 / 1_048_576.0
                ));
            }
        }
    }
    file.flush()?;
    drop(file);

    let _ = progress_tx.send(format!("Checking SHA-256 for {}...", spec.name));
    if !verify_sha256(&part_path, spec.expected_sha256)? {
        fs::remove_file(&part_path)?;
        bail!("SHA-256 mismatch for {}", spec.name);
    }

    fs::rename(&part_path, &final_path)?;
    Ok(final_path)
}

pub fn verify_sha256(path: &Path, expected_hex: &str) -> Result<bool> {
    if expected_hex.is_empty() {
        return Ok(true); // Allow skipping when pin is configured dynamically
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hex::encode(hasher.finalize());
    Ok(actual.eq_ignore_ascii_case(expected_hex))
}
