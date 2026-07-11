use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PromptFile {
    pub(crate) text: String,
    pub(crate) bytes: usize,
}

pub(crate) fn read_prompt_file(
    path: &Path,
    limit: u64,
    reject_symlink: bool,
) -> anyhow::Result<PromptFile> {
    if reject_symlink && fs::symlink_metadata(path)?.file_type().is_symlink() {
        anyhow::bail!("prompt file must not be a symlink: {}", path.display());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        anyhow::bail!("prompt file must be a regular file: {}", path.display());
    }
    let read_limit = limit
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("prompt file limit is too large: {limit}"))?;
    let mut bytes = Vec::new();
    file.take(read_limit).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        anyhow::bail!(
            "prompt file exceeds limit (exceeding); limit is {limit} bytes: {}",
            path.display()
        );
    }
    let bytes_len = bytes.len();
    let text = String::from_utf8(bytes)
        .map_err(|_| anyhow::anyhow!("prompt file is not valid UTF-8: {}", path.display()))?;
    Ok(PromptFile {
        text,
        bytes: bytes_len,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn accepts_exact_limit_and_rejects_limit_plus_one() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("prompt.md");
        fs::write(&path, b"1234").unwrap();
        assert_eq!(read_prompt_file(&path, 4, false).unwrap().bytes, 4);
        fs::write(&path, b"12345").unwrap();
        let error = read_prompt_file(&path, 4, false).unwrap_err().to_string();
        assert!(error.contains("exceeds"));
    }

    #[test]
    fn rejects_invalid_utf8_without_echoing_bytes() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("prompt.md");
        fs::write(&path, [b'a', 0xff]).unwrap();
        let error = read_prompt_file(&path, 2, false).unwrap_err().to_string();
        assert!(error.contains("not valid UTF-8"));
        assert!(!error.contains("0xff"));
    }

    #[cfg(unix)]
    #[test]
    fn optionally_rejects_symlink() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new().unwrap();
        let target = temp.path().join("target.md");
        let link = temp.path().join("link.md");
        fs::write(&target, "secret").unwrap();
        symlink(&target, &link).unwrap();
        let error = read_prompt_file(&link, 64, true).unwrap_err().to_string();
        assert!(error.contains("symlink"));
        assert_eq!(read_prompt_file(&link, 64, false).unwrap().text, "secret");
    }
}
