use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const MAX_FILE: u64 = 128 * 1024 * 1024;
const GUI: &str = "GimpPaletteConverter";
const CLI: &str = "GimpPaletteConverter-cli";

#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
    pub digest: Option<String>,
}

#[derive(Default)]
pub struct Progress {
    completed: AtomicU64,
    total: AtomicU64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            return 0.0;
        }
        (self.completed.load(Ordering::Relaxed) as f32 / total as f32).clamp(0.0, 1.0)
    }
}

pub struct PreparedUpdate {
    pub version: String,
    staging: tempfile::TempDir,
    executable: PathBuf,
    original_digest: String,
    gui: PathBuf,
    cli: Option<(PathBuf, PathBuf)>,
}

fn asset<'a>(assets: &'a [Asset], name: &str, tag: &str) -> Result<&'a Asset, String> {
    let asset = assets
        .iter()
        .find(|asset| asset.name == name)
        .ok_or_else(|| {
            format!("The release is missing {name}. Download it manually from GitHub.")
        })?;
    let expected = format!(
        "{}/releases/download/{tag}/{name}",
        crate::settings::REPOSITORY
    );
    if asset.browser_download_url != expected {
        return Err("The update asset has an unexpected download URL.".into());
    }
    if asset.size == 0 || asset.size > MAX_FILE {
        return Err("The update asset has an invalid or unsupported size.".into());
    }
    expected_digest(asset)?;
    Ok(asset)
}

fn expected_digest(asset: &Asset) -> Result<&str, String> {
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"));
    match digest {
        Some(value) if value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) => Ok(value),
        _ => Err("GitHub did not provide a SHA-256 digest for this asset. Please download this release manually.".into()),
    }
}

fn digest_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn download(asset: &Asset, destination: &Path, progress: &Progress) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .into();
    let mut response = agent
        .get(&asset.browser_download_url)
        .header(
            "User-Agent",
            concat!("GimpPaletteConverter/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|error| format!("Could not download {}: {error}", asset.name))?;
    let mut reader = response.body_mut().as_reader().take(asset.size + 1);
    let mut file = File::create(destination).map_err(|error| error.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    let mut downloaded = 0;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        downloaded += count as u64;
        if downloaded > asset.size {
            return Err("The downloaded file is larger than expected.".into());
        }
        file.write_all(&buffer[..count])
            .map_err(|error| error.to_string())?;
        hash.update(&buffer[..count]);
        progress
            .completed
            .fetch_add(count as u64, Ordering::Relaxed);
    }
    if downloaded != asset.size {
        return Err("The update download was incomplete.".into());
    }
    let actual = format!("{:x}", hash.finalize());
    if !actual.eq_ignore_ascii_case(expected_digest(asset)?) {
        return Err("The downloaded update failed its SHA-256 check.".into());
    }
    file.sync_all().map_err(|error| error.to_string())
}

fn extract_linux(
    archive: &Path,
    directory: &Path,
    need_cli: bool,
) -> Result<(PathBuf, Option<PathBuf>), String> {
    let decoder = GzDecoder::new(File::open(archive).map_err(|error| error.to_string())?);
    let mut archive = tar::Archive::new(decoder.take(2 * MAX_FILE + 1024 * 1024));
    let mut gui = None;
    let mut cli = None;
    for (index, entry) in archive
        .entries()
        .map_err(|error| error.to_string())?
        .enumerate()
    {
        if index > 64 {
            return Err("The update archive has too many entries.".into());
        }
        let mut entry = entry.map_err(|error| error.to_string())?;
        let path = entry
            .path()
            .map_err(|error| error.to_string())?
            .into_owned();
        let mut parts = Vec::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::Normal(name) => parts.push(name.to_owned()),
                _ => return Err("The update archive contains an unsafe path.".into()),
            }
        }
        if parts.len() != 1 {
            continue;
        }
        let name = parts[0].to_str().unwrap_or_default();
        if name != GUI && (name != CLI || !need_cli) {
            continue;
        }
        if !entry.header().entry_type().is_file() || entry.size() > MAX_FILE {
            return Err("The update archive contains an invalid executable.".into());
        }
        if (name == GUI && gui.is_some()) || (name == CLI && cli.is_some()) {
            return Err("The update archive contains duplicate executables.".into());
        }
        let destination = directory.join(name);
        let mut file = File::create(&destination).map_err(|error| error.to_string())?;
        let expected = entry.size();
        let written = io::copy(&mut entry.by_ref().take(MAX_FILE + 1), &mut file)
            .map_err(|error| error.to_string())?;
        if written != expected || written > MAX_FILE {
            return Err("The extracted update is incomplete.".into());
        }
        file.sync_all().map_err(|error| error.to_string())?;
        if name == GUI {
            gui = Some(destination);
        } else {
            cli = Some(destination);
        }
    }
    let gui = gui.ok_or("The Linux archive does not contain the application.")?;
    if need_cli && cli.is_none() {
        return Err("The Linux archive does not contain the installed CLI.".into());
    }
    Ok((gui, cli))
}

fn validate_binary(path: &Path, platform: &str) -> Result<(), String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut header = [0; 64];
    file.read_exact(&mut header)
        .map_err(|_| "The downloaded executable is incomplete.".to_owned())?;
    let valid = match platform {
        "windows" if &header[..2] == b"MZ" => {
            let offset = u32::from_le_bytes(header[60..64].try_into().unwrap());
            if offset > 1024 * 1024 {
                return Err("The Windows executable has an invalid header.".into());
            }
            file.seek(SeekFrom::Start(u64::from(offset)))
                .map_err(|error| error.to_string())?;
            let mut pe = [0; 6];
            file.read_exact(&mut pe)
                .map_err(|error| error.to_string())?;
            &pe[..4] == b"PE\0\0" && pe[4..] == [0x64, 0x86]
        }
        "linux" => {
            &header[..4] == b"\x7fELF"
                && header[4] == 2
                && header[5] == 1
                && header[18..20] == [0x3e, 0]
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err("The release does not contain a compatible x64 executable.".into())
    }
}

pub fn prepare(
    version: &str,
    tag: &str,
    assets: &[Asset],
    progress: &Progress,
) -> Result<PreparedUpdate, String> {
    if std::env::consts::ARCH != "x86_64" || !matches!(std::env::consts::OS, "windows" | "linux") {
        return Err("Automatic installation currently supports Windows x64 and Linux x64.".into());
    }
    let executable = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|error| error.to_string())?;
    let parent = executable
        .parent()
        .ok_or("The application directory is unavailable.")?;
    let extension = if cfg!(windows) { ".exe" } else { "" };
    let own_name = executable
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let companion_name = own_name
        .strip_prefix(GUI)
        .map(|suffix| format!("{CLI}{suffix}"))
        .unwrap_or_else(|| format!("{CLI}{extension}"));
    let companion = parent.join(companion_name);
    let cli_target = if companion.is_file() {
        if fs::symlink_metadata(&companion)
            .map_err(|error| error.to_string())?
            .file_type()
            .is_symlink()
        {
            return Err(
                "The CLI is a symbolic link. Please update this installation manually.".into(),
            );
        }
        Some(companion)
    } else {
        None
    };
    let original_digest = digest_file(&executable)?;
    let staging = tempfile::Builder::new()
        .prefix(".gpc-update-")
        .tempdir_in(parent)
        .map_err(|error| format!("The application folder must be writable to update: {error}"))?;
    let (gui, cli_source) = if cfg!(windows) {
        let gui_asset = asset(assets, "GimpPaletteConverter.exe", tag)?;
        let cli_asset = if cli_target.is_some() {
            Some(asset(assets, "GimpPaletteConverter-cli.exe", tag)?)
        } else {
            None
        };
        progress.total.store(
            gui_asset.size + cli_asset.map_or(0, |asset| asset.size),
            Ordering::Relaxed,
        );
        let gui = staging.path().join("gui.exe");
        download(gui_asset, &gui, progress)?;
        let cli = if let Some(asset) = cli_asset {
            let path = staging.path().join("cli.exe");
            download(asset, &path, progress)?;
            Some(path)
        } else {
            None
        };
        (gui, cli)
    } else {
        let asset = asset(assets, "GimpPaletteConverter-linux-x86_64.tar.gz", tag)?;
        progress.total.store(asset.size, Ordering::Relaxed);
        let archive = staging.path().join("package.tar.gz");
        download(asset, &archive, progress)?;
        extract_linux(&archive, staging.path(), cli_target.is_some())?
    };
    validate_binary(&gui, std::env::consts::OS)?;
    let cli = match (cli_source, cli_target) {
        (Some(source), Some(target)) => {
            validate_binary(&source, std::env::consts::OS)?;
            fs::set_permissions(
                &source,
                fs::metadata(&target)
                    .map_err(|error| error.to_string())?
                    .permissions(),
            )
            .map_err(|error| error.to_string())?;
            Some((source, target))
        }
        _ => None,
    };
    Ok(PreparedUpdate {
        version: version.into(),
        staging,
        executable,
        original_digest,
        gui,
        cli,
    })
}

impl PreparedUpdate {
    pub fn install(self) -> Result<(), String> {
        self.install_with(|path| self_replace::self_replace(path))
    }

    fn rollback_cli(&self, backup: &Path) -> io::Result<()> {
        if let Some((source, target)) = &self.cli {
            if target.exists() {
                fs::rename(target, source)?;
            }
            fs::rename(backup, target)?;
        }
        Ok(())
    }

    fn install_with(
        self,
        replace_current: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(), String> {
        if digest_file(&self.executable)? != self.original_digest {
            return Err("The application changed after downloading the update. Please restart and check again.".into());
        }
        let backup = self.staging.path().join("previous-cli");
        if let Some((source, target)) = &self.cli {
            fs::rename(target, &backup)
                .map_err(|error| format!("Could not prepare the CLI update: {error}"))?;
            if let Err(error) = fs::rename(source, target) {
                if let Err(rollback) = self.rollback_cli(&backup) {
                    let recovery = self.staging.keep();
                    return Err(format!(
                        "CLI update failed: {error}. Restore the previous CLI from {} (rollback: {rollback}).",
                        recovery.join("previous-cli").display()
                    ));
                }
                return Err(format!("Could not update the CLI: {error}"));
            }
        }
        if let Err(error) = replace_current(&self.gui) {
            if self.cli.is_some() {
                if let Err(rollback) = self.rollback_cli(&backup) {
                    let recovery = self.staging.keep();
                    return Err(format!(
                        "Update failed: {error}. Restore the previous CLI from {} (rollback: {rollback}).",
                        recovery.join("previous-cli").display()
                    ));
                }
            }
            return Err(format!("Could not install the application update: {error}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_asset_origin_size_and_digest() {
        let mut candidate = Asset {
            name: "GimpPaletteConverter.exe".into(),
            browser_download_url: format!(
                "{}/releases/download/v0.2.0/GimpPaletteConverter.exe",
                crate::settings::REPOSITORY
            ),
            size: 128,
            digest: Some(format!("sha256:{}", "a".repeat(64))),
        };
        assert!(asset(&[candidate.clone()], &candidate.name, "v0.2.0").is_ok());
        candidate.size = 0;
        assert!(asset(&[candidate.clone()], &candidate.name, "v0.2.0").is_err());
        candidate.size = 128;
        candidate.browser_download_url = "https://example.com/tool.exe".into();
        assert!(asset(&[candidate.clone()], &candidate.name, "v0.2.0").is_err());
        candidate.digest = None;
        assert!(expected_digest(&candidate).is_err());
    }

    #[test]
    fn restores_cli_when_gui_replacement_fails() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("app");
        let cli = root.path().join("cli");
        fs::write(&executable, "old GUI").unwrap();
        fs::write(&cli, "old CLI").unwrap();
        let staging = tempfile::tempdir_in(root.path()).unwrap();
        let new_gui = staging.path().join("gui");
        let new_cli = staging.path().join("cli");
        fs::write(&new_gui, "new GUI").unwrap();
        fs::write(&new_cli, "new CLI").unwrap();
        let update = PreparedUpdate {
            version: "0.2.0".into(),
            original_digest: digest_file(&executable).unwrap(),
            executable: executable.clone(),
            staging,
            gui: new_gui,
            cli: Some((new_cli, cli.clone())),
        };
        assert!(
            update
                .install_with(|_| Err(io::Error::other("mock replacement failure")))
                .is_err()
        );
        assert_eq!(fs::read_to_string(executable).unwrap(), "old GUI");
        assert_eq!(fs::read_to_string(cli).unwrap(), "old CLI");
    }

    #[test]
    fn reads_linux_bundle_without_extracting_unrelated_files() {
        let root = tempfile::tempdir().unwrap();
        let archive_path = root.path().join("bundle.tar.gz");
        let compressed = flate2::write::GzEncoder::new(
            File::create(&archive_path).unwrap(),
            flate2::Compression::default(),
        );
        let mut archive = tar::Builder::new(compressed);
        for name in [GUI, CLI, "unrelated"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(4);
            header.set_mode(0o755);
            header.set_cksum();
            archive
                .append_data(&mut header, name, &b"data"[..])
                .unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap();
        let output = root.path().join("output");
        fs::create_dir(&output).unwrap();
        let (gui, cli) = extract_linux(&archive_path, &output, true).unwrap();
        assert!(gui.is_file() && cli.unwrap().is_file());
        assert!(!output.join("unrelated").exists());
    }

    #[test]
    fn validates_executable_platform_before_installation() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("executable");
        let mut elf = [0; 64];
        elf[..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2;
        elf[5] = 1;
        elf[18] = 0x3e;
        fs::write(&path, elf).unwrap();
        assert!(validate_binary(&path, "linux").is_ok());
        assert!(validate_binary(&path, "windows").is_err());
        let mut pe = [0; 70];
        pe[..2].copy_from_slice(b"MZ");
        pe[60] = 64;
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68] = 0x64;
        pe[69] = 0x86;
        fs::write(&path, pe).unwrap();
        assert!(validate_binary(&path, "windows").is_ok());
        assert!(validate_binary(&path, "linux").is_err());
    }
}
