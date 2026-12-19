use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_PROFILE: u64 = 256 * 1024 * 1024;

/// Preserves all Electron fields, including unknown future settings and attachments.
/// The native process must have exclusive profile ownership before writing.
pub struct Profile {
    path: PathBuf,
    _ownership: File,
    saved: Vec<u8>,
    pub data: Value,
}

impl Profile {
    pub fn open(directory: &Path) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let lock = directory.join("native-profile.lock");
        let ownership = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock)?;
        ownership.try_lock().map_err(io::Error::other)?;
        let path = directory.join("hub.json");
        let saved = read_profile(&path)?;
        let data: Value = serde_json::from_slice(&saved)?;
        if data.get("version").and_then(Value::as_u64) != Some(1)
            || !data.get("sessions").is_some_and(Value::is_array)
        {
            return Err(io::Error::other("Unsupported Quorum profile schema"));
        }
        Ok(Self {
            path,
            _ownership: ownership,
            saved,
            data,
        })
    }

    pub fn save(&mut self) -> io::Result<()> {
        if self.data.get("version").and_then(Value::as_u64) != Some(1)
            || !self.data.get("sessions").is_some_and(Value::is_array)
        {
            return Err(io::Error::other("Unsupported Quorum profile schema"));
        }
        if read_profile(&self.path)? != self.saved {
            return Err(io::Error::other(
                "Profile changed externally; native save refused",
            ));
        }
        let bytes = serde_json::to_vec(&self.data)?;
        if bytes.len() as u64 > MAX_PROFILE {
            return Err(io::Error::other("Profile exceeds 256 MiB limit"));
        }
        let temporary = self.path.with_extension("native.tmp");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            file.set_permissions(fs::metadata(&self.path)?.permissions())?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            if read_profile(&self.path)? != self.saved {
                return Err(io::Error::other("Profile changed during save"));
            }
            fs::rename(&temporary, &self.path)
        })();
        drop(file);
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result?;
        self.saved = bytes;
        Ok(())
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        // Other threads may fork a child which briefly inherits this descriptor before exec.
        // Release ownership explicitly rather than waiting for every inherited fd to close.
        let _ = self._ownership.unlock();
    }
}

fn read_profile(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_PROFILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PROFILE {
        return Err(io::Error::other("Profile exceeds 256 MiB limit"));
    }
    Ok(bytes)
}

/// Composes layered system prompts in order: global -> per-provider -> per-chat.
/// Blank layers are omitted and sections already present in `chat` are not duplicated.
pub fn compose_system_prompt(
    global: Option<&str>,
    provider: Option<&str>,
    chat: Option<&str>,
) -> Option<String> {
    let chat_trimmed = chat.map(str::trim).filter(|s| !s.is_empty());
    let mut parts: Vec<&str> = Vec::with_capacity(3);

    for layer in [global, provider] {
        let Some(text) = layer.map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if parts.contains(&text) {
            continue;
        }
        if let Some(chat_text) = chat_trimmed
            && contains_prompt_section(chat_text, text)
        {
            continue;
        }
        parts.push(text);
    }

    if let Some(chat_text) = chat_trimmed
        && !parts.contains(&chat_text)
    {
        parts.push(chat_text);
    }

    if parts.is_empty() {
        return None;
    }
    Some(parts.join("\n\n"))
}

fn contains_prompt_section(haystack: &str, needle: &str) -> bool {
    if haystack == needle {
        return true;
    }
    if haystack.starts_with(needle) && haystack[needle.len()..].starts_with("\n\n") {
        return true;
    }
    if haystack.ends_with(needle) && haystack[..haystack.len() - needle.len()].ends_with("\n\n") {
        return true;
    }
    haystack.contains(&format!("\n\n{needle}\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composes_global_provider_and_chat_prompts_idempotently() {
        assert_eq!(compose_system_prompt(None, Some("  "), Some("")), None);

        let layered = compose_system_prompt(
            Some("Global rule 1\n\nGlobal rule 2"),
            Some("Provider rule"),
            Some("Chat rule"),
        );
        assert_eq!(
            layered.as_deref(),
            Some("Global rule 1\n\nGlobal rule 2\n\nProvider rule\n\nChat rule")
        );

        // Re-composing an already composed prompt must not duplicate any layer.
        let recomposed = compose_system_prompt(
            Some("Global rule 1\n\nGlobal rule 2"),
            Some("Provider rule"),
            layered.as_deref(),
        );
        assert_eq!(recomposed, layered);
    }
}
