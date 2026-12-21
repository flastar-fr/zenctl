use super::{print_json, ConnConfig};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => latest.trim_start_matches('v') != current.trim_start_matches('v'),
    }
}

pub fn expected_asset_name() -> Result<&'static str> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        Ok("zenctl-windows-x64.exe")
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Ok("zenctl-linux-x64")
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64")
    )))]
    {
        bail!(
            "Prebuilt self-update binaries are only published for linux/x86_64 and windows/x86_64 (current: {}/{}).",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    }
}

pub fn verify_binary_magic(bytes: &[u8]) -> Result<()> {
    if bytes.len() < 4 {
        bail!("Downloaded file is too small ({} bytes)", bytes.len());
    }
    #[cfg(target_os = "linux")]
    if &bytes[..4] != b"\x7fELF" {
        bail!("Downloaded file is not a valid Linux ELF binary");
    }
    #[cfg(target_os = "windows")]
    if &bytes[..2] != b"MZ" {
        bail!("Downloaded file is not a valid Windows PE executable");
    }
    #[cfg(target_os = "macos")]
    {
        let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if !matches!(
            magic,
            0xfeedface | 0xfeedfacf | 0xcafebabe | 0xcefaedfe | 0xcffaedfe
        ) {
            bail!("Downloaded file is not a valid macOS Mach-O binary");
        }
    }
    Ok(())
}

pub fn validate_repo(repo: &str) -> Result<()> {
    let Some((owner, name)) = repo.split_once('/') else {
        bail!("Invalid --repo '{repo}': expected owner/name");
    };
    let valid_part = |p: &str| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    if !valid_part(owner) || !valid_part(name) || name.contains('/') {
        bail!("Invalid --repo '{repo}': expected owner/name");
    }
    Ok(())
}

pub fn validate_download_url(url: &str, repo: &str) -> Result<()> {
    let expected_prefix = format!("https://github.com/{repo}/releases/download/");
    if !url.starts_with(&expected_prefix) {
        bail!("Refusing untrusted download URL: {url}");
    }
    if url
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b < 0x20 || b == b'\'')
    {
        bail!("Download URL contains unsafe characters");
    }
    Ok(())
}

pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

pub fn parse_sha256sums(content: &str, asset_name: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let hash = parts.next()?.trim();
        let file = parts.next()?.trim().trim_start_matches('*');
        let base = Path::new(file)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(file);
        if base == asset_name
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn fetch_json_text(url: &str) -> Result<String> {
    #[cfg(not(target_os = "windows"))]
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "-H",
            "User-Agent: zenctl",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
        .context("failed to execute `curl`")?;

    #[cfg(target_os = "windows")]
    let output = match Command::new("curl.exe")
        .args([
            "-fsSL",
            "-H",
            "User-Agent: zenctl",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
    {
        Ok(o) => o,
        Err(_) => Command::new("powershell")
            .env("ZENCTL_URL", url)
            .args([
                "-NoProfile",
                "-Command",
                "(Invoke-WebRequest -UseBasicParsing -Headers @{'User-Agent'='zenctl';'Accept'='application/vnd.github+json'} -Uri $env:ZENCTL_URL).Content",
            ])
            .output()
            .context("failed to execute curl.exe or PowerShell Invoke-WebRequest")?,
    };

    if !output.status.success() {
        bail!(
            "HTTP request to {url} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn download_to_file(url: &str, dest: &Path) -> Result<()> {
    #[cfg(not(target_os = "windows"))]
    let status = Command::new("curl")
        .args(["-fsSL", "-H", "User-Agent: zenctl", "-o"])
        .arg(dest)
        .arg(url)
        .status()
        .context("failed to execute `curl` to download release binary")?;

    #[cfg(target_os = "windows")]
    let status = match Command::new("curl.exe")
        .args(["-fsSL", "-H", "User-Agent: zenctl", "-o"])
        .arg(dest)
        .arg(url)
        .status()
    {
        Ok(s) => s,
        Err(_) => Command::new("powershell")
            .env("ZENCTL_URL", url)
            .env("ZENCTL_DEST", dest)
            .args([
                "-NoProfile",
                "-Command",
                "Invoke-WebRequest -UseBasicParsing -Headers @{'User-Agent'='zenctl'} -Uri $env:ZENCTL_URL -OutFile $env:ZENCTL_DEST",
            ])
            .status()
            .context("failed to download release binary")?,
    };

    if !status.success() {
        bail!("Failed to download {url}");
    }
    Ok(())
}

fn install_atomically(tmp_path: &Path, exe_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(tmp_path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(tmp_path, perms)?;
        std::fs::rename(tmp_path, exe_path).with_context(|| {
            format!(
                "failed to replace {} with {}",
                exe_path.display(),
                tmp_path.display()
            )
        })?;
        // Restart any running native-host so the Zen extension picks up the new binary.
        let _ = Command::new("pkill")
            .args(["-f", "[z]enctl native-host"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        Ok(())
    }
    #[cfg(windows)]
    {
        let old_path = exe_path.with_extension("exe.old");
        let _ = std::fs::remove_file(&old_path);
        std::fs::rename(exe_path, &old_path)
            .with_context(|| format!("failed to move current binary to {}", old_path.display()))?;
        if let Err(err) = std::fs::rename(tmp_path, exe_path) {
            let _ = std::fs::rename(&old_path, exe_path);
            return Err(err).context("failed to move updated binary into place");
        }
        Ok(())
    }
}

pub fn run(cfg: &ConnConfig, check: bool, force: bool, repo: &str) -> Result<()> {
    validate_repo(repo)?;
    let current = env!("CARGO_PKG_VERSION");
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let release_json: Value = serde_json::from_str(&fetch_json_text(&api_url)?)
        .context("failed to parse GitHub Releases API JSON")?;

    let tag = release_json
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("GitHub release response missing tag_name"))?;
    let latest = tag.trim_start_matches('v');
    let update_available = is_newer_version(latest, current);

    let asset_name = expected_asset_name()?;
    let download_url = release_json
        .get("assets")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("name").and_then(Value::as_str) == Some(asset_name))
        })
        .and_then(|a| a.get("browser_download_url").and_then(Value::as_str))
        .ok_or_else(|| anyhow!("Release {tag} does not contain asset '{asset_name}'"))?
        .to_string();
    validate_download_url(&download_url, repo)?;

    let sums_url = release_json
        .get("assets")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("name").and_then(Value::as_str) == Some("SHA256SUMS"))
        })
        .and_then(|a| a.get("browser_download_url").and_then(Value::as_str))
        .ok_or_else(|| anyhow!("Release {tag} is missing SHA256SUMS; refusing unverified update."))?
        .to_string();
    validate_download_url(&sums_url, repo)?;

    if check || (!update_available && !force) {
        let out = json!({
            "repo": repo,
            "currentVersion": current,
            "latestVersion": latest,
            "tag": tag,
            "asset": asset_name,
            "downloadUrl": download_url,
            "updateAvailable": update_available,
            "updated": false,
        });
        if cfg.json {
            return print_json(&out);
        }
        if update_available {
            println!("Update available: v{current} -> v{latest} ({asset_name})");
            println!("Run `zenctl self-update` to install.");
        } else {
            println!("zenctl is already up to date (v{current}, latest is v{latest}).");
        }
        return Ok(());
    }

    let exe_path = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .context("failed to resolve current zenctl executable path")?;
    let parent = exe_path
        .parent()
        .ok_or_else(|| anyhow!("executable has no parent directory"))?;
    let tmp_path: PathBuf = parent.join(format!(".zenctl-update-{}.tmp", std::process::id()));
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)
        .with_context(|| format!("failed to create temp file {}", tmp_path.display()))?;

    if let Err(err) = (|| -> Result<()> {
        download_to_file(&download_url, &tmp_path)?;
        let bytes = std::fs::read(&tmp_path)?;
        verify_binary_magic(&bytes)?;
        let sums_text = fetch_json_text(&sums_url)?;
        let expected = parse_sha256sums(&sums_text, asset_name)
            .ok_or_else(|| anyhow!("SHA256SUMS does not contain an entry for '{asset_name}'"))?;
        let actual = sha256_hex(&bytes);
        if actual != expected {
            bail!("SHA-256 mismatch for {asset_name}: expected {expected}, got {actual}");
        }
        install_atomically(&tmp_path, &exe_path)?;
        Ok(())
    })() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    let out = json!({
        "repo": repo,
        "previousVersion": current,
        "installedVersion": latest,
        "tag": tag,
        "asset": asset_name,
        "path": exe_path.display().to_string(),
        "updated": true,
    });
    if cfg.json {
        return print_json(&out);
    }
    println!(
        "Updated zenctl: v{current} -> v{latest} ({})",
        exe_path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_compares_semver() {
        assert_eq!(parse_semver("v0.1.6"), Some((0, 1, 6)));
        assert_eq!(parse_semver("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("v0.1.7", "0.1.6"));
        assert!(is_newer_version("0.2.0", "0.1.9"));
        assert!(!is_newer_version("v0.1.6", "0.1.6"));
        assert!(!is_newer_version("0.1.5", "0.1.6"));
    }

    #[test]
    fn verifies_platform_binary_magic() {
        assert!(verify_binary_magic(b"<html>").is_err());
        #[cfg(target_os = "linux")]
        assert!(verify_binary_magic(b"\x7fELF\x02\x01\x01\x00").is_ok());
        #[cfg(target_os = "windows")]
        assert!(verify_binary_magic(b"MZ\x90\x00").is_ok());
    }

    #[test]
    fn validates_repo_and_download_url() {
        assert!(validate_repo("flastar-fr/zenctl").is_ok());
        assert!(validate_repo("flastar-fr/zenctl/extra").is_err());
        assert!(validate_repo("../evil").is_err());
        assert!(validate_repo("owner/name'quote").is_err());

        assert!(validate_download_url(
            "https://github.com/flastar-fr/zenctl/releases/download/v0.1.9/zenctl-linux-x64",
            "flastar-fr/zenctl"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://evil.example/zenctl-linux-x64",
            "flastar-fr/zenctl"
        )
        .is_err());
    }

    #[test]
    fn sha256_hex_matches_rfc_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parses_sha256sums_lines() {
        let sums = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  ./zenctl-linux-x64\n\
                    e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 *zenctl-windows-x64.exe\n";
        assert_eq!(
            parse_sha256sums(sums, "zenctl-linux-x64").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            parse_sha256sums(sums, "zenctl-windows-x64.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert!(parse_sha256sums(sums, "missing").is_none());
    }
}
