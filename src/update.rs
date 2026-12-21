//! Read the release feed used by existing installs. Bind each signed download
//! to the platform and version through the Minisign trusted comment.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;
use std::{collections::HashMap, env, fs, path::Path, process::Command, time::Duration};

pub const RELEASES: &str = "https://github.com/shahriyardx/headroom/releases";
#[derive(Deserialize)]
struct Feed {
    version: String,
    platforms: HashMap<String, Artifact>,
}
#[derive(Clone, Deserialize)]
struct Artifact {
    url: String,
    signature: String,
}

#[derive(Clone)]
pub struct Release {
    pub version: Version,
    pub manual: bool,
    name: String,
    artifact: Option<Artifact>,
}

fn download(url: &str, limit: u64) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into();
    Ok(agent
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()?)
}

fn target(v: &Version) -> Option<(String, String)> {
    let arch = env::consts::ARCH;
    if cfg!(target_os = "macos") {
        return Some((
            format!("darwin-{arch}"),
            format!("Headroom_{v}_universal.app.tar.gz"),
        ));
    }
    if arch != "x86_64" {
        return None;
    }
    if cfg!(windows) {
        return Some((
            "windows-x86_64".into(),
            format!("Headroom_{v}_x64-setup.exe"),
        ));
    }
    if env::var_os("APPIMAGE").is_some() {
        return Some((
            "linux-x86_64-appimage".into(),
            format!("Headroom_{v}_amd64.AppImage"),
        ));
    }
    if env::current_exe().ok()?.as_path() == Path::new("/usr/bin/headroom") {
        if Path::new("/var/lib/dpkg/info/headroom.list").exists() {
            return Some(("linux-x86_64-deb".into(), format!("Headroom_{v}_amd64.deb")));
        }
        if Command::new("rpm")
            .args(["-q", "headroom"])
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some((
                "linux-x86_64-rpm".into(),
                format!("Headroom-{v}-1.x86_64.rpm"),
            ));
        }
    }
    None
}

pub fn check() -> Result<Option<Release>> {
    let mut feed: Feed = serde_json::from_slice(&download(
        &format!("{RELEASES}/latest/download/latest.json"),
        1_000_000,
    )?)?;
    let version = Version::parse(&feed.version)?;
    if version <= Version::parse(env!("CARGO_PKG_VERSION"))? {
        return Ok(None);
    }
    let (key, name) = target(&version).unwrap_or_default();
    let artifact = feed.platforms.remove(&key);
    Ok(Some(Release {
        version,
        name,
        manual: artifact.is_none(),
        artifact,
    }))
}

fn verify(public: &str, signature: &str, name: &str, bytes: &[u8]) -> Result<()> {
    let signature = Signature::decode(&String::from_utf8(STANDARD.decode(signature)?)?)?;
    PublicKey::decode(public)?.verify(bytes, &signature, false)?;
    ensure!(
        signature.trusted_comment() == name,
        "Update name does not match the signature"
    );
    Ok(())
}

impl Release {
    pub fn install(&self) -> Result<()> {
        let artifact = self
            .artifact
            .as_ref()
            .context("Download this release manually")?;
        ensure!(
            artifact.url == format!("{RELEASES}/download/v{}/{}", self.version, self.name),
            "Unexpected update URL"
        );
        let data = download(&artifact.url, 300_000_000)?;
        verify(
            include_str!("../packaging/updater.pub"),
            &artifact.signature,
            &self.name,
            &data,
        )?;
        let stage = tempfile::tempdir()?;
        let file = stage.path().join(&self.name);
        fs::write(&file, &data)?;
        #[cfg(target_os = "linux")]
        {
            use std::{io::Write, os::unix::fs::PermissionsExt};
            if self.name.ends_with(".AppImage") {
                let app = std::path::PathBuf::from(
                    env::var_os("APPIMAGE").context("Missing AppImage path")?,
                );
                ensure!(
                    app.is_absolute() && app.is_file() && !app.is_symlink(),
                    "Invalid AppImage location"
                );
                let mut next =
                    tempfile::NamedTempFile::new_in(app.parent().context("Missing parent")?)?;
                next.write_all(&data)?;
                next.as_file()
                    .set_permissions(fs::Permissions::from_mode(0o755))?;
                next.as_file().sync_all()?;
                drop(next.persist(&app)?);
                Command::new(app)
                    .env_remove("APPIMAGE")
                    .env_remove("APPDIR")
                    .arg("--appimage-extract-and-run")
                    .spawn()?;
            } else {
                let args = if self.name.ends_with(".deb") {
                    ["/usr/bin/dpkg", "-i"]
                } else {
                    ["/usr/bin/rpm", "-U"]
                };
                ensure!(
                    Command::new("pkexec")
                        .args(args)
                        .arg(file)
                        .status()?
                        .success(),
                    "Package installation cancelled or failed"
                );
                Command::new(env::current_exe()?).spawn()?;
            }
        }
        #[cfg(windows)]
        {
            Command::new(file).args(["/S", "/RESTART"]).spawn()?;
            let _ = stage.keep();
        }
        #[cfg(target_os = "macos")]
        {
            let exe = env::current_exe()?;
            let app = exe.ancestors().nth(3).context("Missing app bundle")?;
            ensure!(
                app.ends_with("Headroom.app"),
                "Install Headroom in Applications first"
            );
            let dir = tempfile::tempdir_in(app.parent().context("No Applications folder")?)?;
            ensure!(
                Command::new("/usr/bin/tar")
                    .arg("-xzf")
                    .arg(file)
                    .arg("-C")
                    .arg(dir.path())
                    .status()?
                    .success(),
                "Cannot unpack update"
            );
            let old = dir.path().join("previous.app");
            fs::rename(app, &old)?;
            if let Err(e) = fs::rename(dir.path().join("Headroom.app"), app) {
                let _ = dir.keep();
                fs::rename(old, app)?;
                return Err(e.into());
            }
            Command::new("/usr/bin/open").arg("-n").arg(app).spawn()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_signed_bytes_and_exact_package_name() {
        let keys = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let public = keys.pk.to_box().unwrap().to_string();
        let sig = minisign::sign(
            Some(&keys.pk),
            &keys.sk,
            &b"app"[..],
            Some("release.deb"),
            None,
        )
        .unwrap();
        let signature = STANDARD.encode(sig.to_string());
        verify(&public, &signature, "release.deb", b"app").unwrap();
        assert!(verify(&public, &signature, "release.deb", b"other").is_err());
        assert!(verify(&public, &signature, "other.deb", b"app").is_err());
    }
}
