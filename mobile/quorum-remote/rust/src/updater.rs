use crate::protocol::UpdateReleaseInfo;
use rustls::{ClientConfig, RootCertStore};
use rustls_pki_types::ServerName;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{cmp::Ordering, path::Path, sync::Arc, time::Duration};
use tokio::{
    fs::{self, File},
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use tokio_rustls::TlsConnector;

const RELEASES_API_URL: &str = "https://api.github.com/repos/ezTxmMC/quorum/releases?per_page=15";
const USER_AGENT: &str = "Quorum-Remote-Android";
const MAX_REDIRECTS: usize = 6;
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    rank: u8,
    pre_label: String,
}

fn parse_version(raw: &str) -> Option<ParsedVersion> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };
    let mut nums = core.split('.');
    let major = nums.next()?.parse::<u64>().ok()?;
    let minor = nums.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = nums.next().unwrap_or("0").parse::<u64>().ok()?;
    let (rank, pre_label) = match pre {
        None => (3, String::new()),
        Some(label) => {
            let lower = label.to_ascii_lowercase();
            let rank = if lower.starts_with("release.") {
                3
            } else if lower.starts_with("beta.") || lower.starts_with("rc.") {
                2
            } else {
                1
            };
            (rank, lower)
        }
    };
    Some(ParsedVersion {
        major,
        minor,
        patch,
        rank,
        pre_label,
    })
}

fn release_matches_channel(release: &GitHubRelease, channel: &str) -> bool {
    if release.draft {
        return false;
    }
    let tag = release.tag_name.to_ascii_lowercase();
    let is_dev = tag.contains("-dev.");
    let is_beta = tag.contains("-beta.") || tag.contains("-rc.");
    match channel {
        "dev" => true,
        "beta" => !is_dev,
        _ => !release.prerelease && !is_dev && !is_beta,
    }
}

pub fn is_newer_version(current_tag: &str, candidate_tag: &str, channel: &str) -> bool {
    let current_norm = current_tag.trim().trim_start_matches(['v', 'V']);
    let candidate_norm = candidate_tag.trim().trim_start_matches(['v', 'V']);
    if current_norm.eq_ignore_ascii_case(candidate_norm) {
        return false;
    }
    let (Some(cur), Some(cand)) = (parse_version(current_norm), parse_version(candidate_norm))
    else {
        return true;
    };
    match (cand.major, cand.minor, cand.patch).cmp(&(cur.major, cur.minor, cur.patch)) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => {
            if cand.rank == cur.rank {
                // Dev builds embed commit hashes (not monotonic numbers), so any distinct newer release tag counts.
                if cand.rank == 1 {
                    return cand.pre_label != cur.pre_label;
                }
                return cand.pre_label > cur.pre_label;
            }
            // Explicit channel switch (e.g. from 1.0.0 to 1.0.0-beta.1 or 1.0.0-dev.*) is allowed on the same base version.
            if channel == "dev" || channel == "beta" {
                return true;
            }
            cand.rank > cur.rank
        }
    }
}

pub async fn check_for_update(
    current_version: &str,
    channel: &str,
) -> Result<Option<UpdateReleaseInfo>, String> {
    let body = fetch_https_bytes(RELEASES_API_URL, MAX_TEXT_BYTES).await?;
    let releases: Vec<GitHubRelease> = serde_json::from_slice(&body)
        .map_err(|error| format!("Ungültige GitHub-Release-Antwort: {error}"))?;

    for release in releases {
        if !release_matches_channel(&release, channel) {
            continue;
        }
        let Some(apk_asset) = release.assets.iter().find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.starts_with("quorum-remote") && lower.ends_with(".apk")
        }) else {
            continue;
        };

        if !is_newer_version(current_version, &release.tag_name, channel) {
            return Ok(None);
        }

        let sha256_url = release
            .assets
            .iter()
            .find(|asset| asset.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
            .map(|asset| asset.browser_download_url.clone());

        return Ok(Some(UpdateReleaseInfo {
            tag: release.tag_name.clone(),
            title: release
                .name
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| release.tag_name.clone()),
            notes: release.body.unwrap_or_default(),
            published_at: release.published_at.unwrap_or_default(),
            html_url: release.html_url.unwrap_or_default(),
            asset_name: apk_asset.name.clone(),
            download_url: apk_asset.browser_download_url.clone(),
            asset_size: apk_asset.size,
            sha256_url,
        }));
    }

    Ok(None)
}

pub async fn download_update_apk<F>(
    data_dir: &Path,
    release: &UpdateReleaseInfo,
    mut on_progress: F,
) -> Result<String, String>
where
    F: FnMut(u64, u64),
{
    let updates_dir = data_dir.join("updates");
    fs::create_dir_all(&updates_dir)
        .await
        .map_err(|error| format!("Update-Ordner konnte nicht erstellt werden: {error}"))?;

    let safe_name = sanitize_apk_name(&release.asset_name);
    let final_path = updates_dir.join(&safe_name);
    let part_path = updates_dir.join(format!("{safe_name}.part"));

    let expected_hash = match &release.sha256_url {
        Some(url) => fetch_expected_sha256(url, &release.asset_name)
            .await
            .ok()
            .flatten(),
        None => None,
    };

    let (mut stream, headers, initial_body) = open_https_get(&release.download_url).await?;
    let total = headers.content_length.unwrap_or(release.asset_size);

    let mut file = File::create(&part_path)
        .await
        .map_err(|error| format!("APK-Datei konnte nicht geschrieben werden: {error}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;

    if headers.chunked {
        let decoded = read_chunked_into(
            &mut stream,
            initial_body,
            &mut file,
            &mut hasher,
            total,
            &mut on_progress,
        )
        .await?;
        downloaded = decoded;
    } else {
        if !initial_body.is_empty() {
            file.write_all(&initial_body)
                .await
                .map_err(|error| format!("Schreibfehler: {error}"))?;
            hasher.update(&initial_body);
            downloaded += initial_body.len() as u64;
            on_progress(downloaded, total);
        }
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            let read = tokio::time::timeout(Duration::from_secs(30), stream.read(&mut buf))
                .await
                .map_err(|_| "Zeitüberschreitung beim Herunterladen.".to_owned())?
                .map_err(|error| format!("Netzwerkfehler beim Download: {error}"))?;
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read])
                .await
                .map_err(|error| format!("Schreibfehler: {error}"))?;
            hasher.update(&buf[..read]);
            downloaded += read as u64;
            on_progress(downloaded, total);
            if let Some(expected_len) = headers.content_length
                && downloaded >= expected_len
            {
                break;
            }
        }
    }

    file.flush()
        .await
        .map_err(|error| format!("Flush fehlgeschlagen: {error}"))?;
    drop(file);

    if downloaded < 100_000 {
        let _ = fs::remove_file(&part_path).await;
        return Err("Heruntergeladene APK ist unvollständig.".to_owned());
    }

    if let Some(expected) = expected_hash {
        let actual = hex_lower(&hasher.finalize());
        if !actual.eq_ignore_ascii_case(&expected) {
            let _ = fs::remove_file(&part_path).await;
            return Err("SHA-256-Prüfsumme der APK stimmt nicht überein.".to_owned());
        }
    }

    // Remove older cached APKs so app storage stays clean.
    if let Ok(mut entries) = fs::read_dir(&updates_dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if path != part_path && path != final_path {
                let _ = fs::remove_file(path).await;
            }
        }
    }

    fs::rename(&part_path, &final_path)
        .await
        .map_err(|error| format!("APK konnte nicht finalisiert werden: {error}"))?;

    Ok(safe_name)
}

fn sanitize_apk_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        .collect();
    if cleaned.ends_with(".apk") && cleaned.len() > 4 {
        cleaned
    } else {
        "Quorum-Remote-update.apk".to_owned()
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

async fn fetch_expected_sha256(url: &str, asset_name: &str) -> Result<Option<String>, String> {
    let raw = fetch_https_bytes(url, 256 * 1024).await?;
    let text = String::from_utf8_lossy(&raw);
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let normalized = name.trim_start_matches('*');
        if normalized == asset_name && hash.len() == 64 {
            return Ok(Some(hash.to_owned()));
        }
    }
    Ok(None)
}

struct ParsedUrl {
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_https_url(url: &str) -> Result<ParsedUrl, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("Nur HTTPS-URLs werden für Updates unterstützt: {url}"))?;
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_owned()),
        None => (rest, "/".to_owned()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.contains(']') => (
            h.to_owned(),
            p.parse::<u16>()
                .map_err(|_| format!("Ungültiger Port in URL: {url}"))?,
        ),
        _ => (authority.to_owned(), 443),
    };
    if host.is_empty() {
        return Err(format!("Ungültige URL: {url}"));
    }
    Ok(ParsedUrl {
        host,
        port,
        path_and_query,
    })
}

struct HttpHead {
    status: u16,
    location: Option<String>,
    content_length: Option<u64>,
    chunked: bool,
}

fn tls_connector() -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

async fn open_https_get(
    start_url: &str,
) -> Result<
    (
        tokio_rustls::client::TlsStream<TcpStream>,
        HttpHead,
        Vec<u8>,
    ),
    String,
> {
    let mut current = start_url.to_owned();
    let connector = tls_connector();

    for _ in 0..=MAX_REDIRECTS {
        let parsed = parse_https_url(&current)?;
        let tcp = tokio::time::timeout(
            Duration::from_secs(15),
            TcpStream::connect((parsed.host.as_str(), parsed.port)),
        )
        .await
        .map_err(|_| "Zeitüberschreitung beim Verbinden zu GitHub.".to_owned())?
        .map_err(|error| format!("Verbindungsfehler: {error}"))?;

        let server_name = ServerName::try_from(parsed.host.clone())
            .map_err(|_| format!("Ungültiger Hostname: {}", parsed.host))?;
        let mut tls =
            tokio::time::timeout(Duration::from_secs(15), connector.connect(server_name, tcp))
                .await
                .map_err(|_| "TLS-Handshake-Zeitüberschreitung.".to_owned())?
                .map_err(|error| format!("TLS-Fehler: {error}"))?;

        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {USER_AGENT}\r\nAccept: application/vnd.github+json, application/octet-stream, */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
            parsed.path_and_query, parsed.host
        );
        tls.write_all(request.as_bytes())
            .await
            .map_err(|error| format!("Anfrage konnte nicht gesendet werden: {error}"))?;
        tls.flush()
            .await
            .map_err(|error| format!("Flush fehlgeschlagen: {error}"))?;

        let (head, leftover) = read_http_head(&mut tls).await?;
        if matches!(head.status, 301 | 302 | 303 | 307 | 308) {
            let Some(location) = head.location else {
                return Err("Redirect ohne Ziel-URL erhalten.".to_owned());
            };
            current = if location.starts_with("https://") {
                location
            } else if location.starts_with('/') {
                format!("https://{}{location}", parsed.host)
            } else {
                return Err(format!("Nicht unterstützter Redirect: {location}"));
            };
            continue;
        }
        if head.status < 200 || head.status >= 300 {
            return Err(format!("GitHub antwortete mit HTTP {}.", head.status));
        }
        return Ok((tls, head, leftover));
    }

    Err("Zu viele Weiterleitungen beim Update-Abruf.".to_owned())
}

async fn read_http_head<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<(HttpHead, Vec<u8>), String> {
    let mut raw = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let end = loop {
        let read = tokio::time::timeout(Duration::from_secs(15), stream.read(&mut chunk))
            .await
            .map_err(|_| "Zeitüberschreitung beim Lesen der Antwort.".to_owned())?
            .map_err(|error| format!("Lesefehler: {error}"))?;
        if read == 0 {
            return Err("Unerwartetes Verbindungsende vor HTTP-Header.".to_owned());
        }
        raw.extend_from_slice(&chunk[..read]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if raw.len() > 64 * 1024 {
            return Err("HTTP-Header zu groß.".to_owned());
        }
    };

    let head_str = std::str::from_utf8(&raw[..end])
        .map_err(|_| "Ungültige UTF-8-Header erhalten.".to_owned())?;
    let mut lines = head_str.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);

    let mut location = None;
    let mut content_length = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("location") {
            location = Some(value.trim().to_owned());
        } else if name.eq_ignore_ascii_case("content-length") {
            content_length = value.trim().parse::<u64>().ok();
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }

    Ok((
        HttpHead {
            status,
            location,
            content_length,
            chunked,
        },
        raw[end..].to_vec(),
    ))
}

async fn fetch_https_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let (mut stream, head, mut buf) = open_https_get(url).await?;
    let mut tmp = [0u8; 16 * 1024];
    loop {
        if buf.len() > max_bytes {
            return Err("Antwort überschreitet Größenlimit.".to_owned());
        }
        if let Some(len) = head.content_length
            && buf.len() as u64 >= len
        {
            buf.truncate(len as usize);
            break;
        }
        let read = tokio::time::timeout(Duration::from_secs(20), stream.read(&mut tmp))
            .await
            .map_err(|_| "Zeitüberschreitung beim Laden der Release-Daten.".to_owned())?
            .map_err(|error| format!("Netzwerkfehler: {error}"))?;
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..read]);
    }
    if head.chunked {
        decode_chunked(&buf)
    } else {
        Ok(buf)
    }
}

fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while cursor < raw.len() {
        let Some(rel_end) = raw[cursor..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = std::str::from_utf8(&raw[cursor..cursor + rel_end])
            .map_err(|_| "Ungültige Chunk-Größe.".to_owned())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_line, 16)
            .map_err(|_| format!("Ungültige Chunk-Größe: {size_line}"))?;
        cursor += rel_end + 2;
        if size == 0 {
            break;
        }
        if cursor + size > raw.len() {
            return Err("Abgebrochene Chunked-Antwort.".to_owned());
        }
        out.extend_from_slice(&raw[cursor..cursor + size]);
        cursor += size;
        if raw.get(cursor..cursor + 2) == Some(b"\r\n") {
            cursor += 2;
        }
    }
    Ok(out)
}

async fn read_chunked_into<S, F>(
    stream: &mut S,
    mut buf: Vec<u8>,
    file: &mut File,
    hasher: &mut Sha256,
    total: u64,
    on_progress: &mut F,
) -> Result<u64, String>
where
    S: AsyncRead + Unpin,
    F: FnMut(u64, u64),
{
    let mut downloaded = 0u64;
    let mut tmp = vec![0u8; 32 * 1024];

    loop {
        let size_end = loop {
            if let Some(pos) = buf.windows(2).position(|w| w == b"\r\n") {
                break pos;
            }
            let read = stream
                .read(&mut tmp)
                .await
                .map_err(|error| format!("Download-Fehler: {error}"))?;
            if read == 0 {
                return Ok(downloaded);
            }
            buf.extend_from_slice(&tmp[..read]);
        };

        let size_str = std::str::from_utf8(&buf[..size_end])
            .map_err(|_| "Ungültiger Chunk-Header.".to_owned())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("Ungültige Chunk-Größe: {size_str}"))?;
        buf.drain(..size_end + 2);

        if chunk_len == 0 {
            break;
        }

        let mut remaining = chunk_len;
        while remaining > 0 {
            if !buf.is_empty() {
                let take = remaining.min(buf.len());
                let slice = &buf[..take];
                file.write_all(slice)
                    .await
                    .map_err(|error| format!("Schreibfehler: {error}"))?;
                hasher.update(slice);
                downloaded += take as u64;
                remaining -= take;
                buf.drain(..take);
                on_progress(downloaded, total);
                continue;
            }
            let read = stream
                .read(&mut tmp)
                .await
                .map_err(|error| format!("Download-Fehler: {error}"))?;
            if read == 0 {
                return Err("Download vorzeitig abgebrochen.".to_owned());
            }
            buf.extend_from_slice(&tmp[..read]);
        }

        while buf.len() < 2 {
            let read = stream
                .read(&mut tmp)
                .await
                .map_err(|error| format!("Download-Fehler: {error}"))?;
            if read == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..read]);
        }
        if buf.starts_with(b"\r\n") {
            buf.drain(..2);
        }
    }

    Ok(downloaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_and_prerelease_versions() {
        assert!(is_newer_version("1.0.0", "1.0.1", "release"));
        assert!(is_newer_version("1.0.0-beta.1", "1.0.0", "release"));
        assert!(is_newer_version("1.0.0", "1.0.0-beta.1", "beta"));
        assert!(!is_newer_version("1.0.0-beta.1", "1.0.0-beta.1", "beta"));
        assert!(is_newer_version(
            "1.0.0-dev.aaaa1111",
            "1.0.0-dev.bbbb2222",
            "dev"
        ));
        assert!(is_newer_version(
            "1.0.0-beta.1",
            "1.0.0-dev.bbbb2222",
            "dev"
        ));
        assert!(!is_newer_version("1.0.0", "1.0.0", "release"));
        assert!(!is_newer_version("1.1.0", "1.0.9", "release"));
        assert!(!is_newer_version("1.0.0", "1.0.0-dev.12345678", "release"));
    }

    #[test]
    fn decodes_chunked_transfer_encoding() {
        let raw = b"5\r\nHello\r\n7\r\n Quorum\r\n0\r\n\r\n";
        assert_eq!(decode_chunked(raw).unwrap(), b"Hello Quorum");
    }
}
