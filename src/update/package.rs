use reqwest::blocking::Client;
use ring::digest::{SHA256, digest};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tempfile::TempDir;

const REPO: &str = "Leuconoe/keyfolio";
const MAX_ZIP: u64 = 128 * 1024 * 1024;
pub const CHECK: &str = "업데이트를 확인할 수 없습니다. 잠시 후 다시 시도하세요.";
pub const DOWNLOAD: &str = "다운로드에 실패했습니다. 연결 상태를 확인하세요.";
pub const INVALID: &str = "업데이트 파일을 검증하지 못했습니다. 설치를 중단했습니다.";
pub const INSTALL: &str = "업데이트에 실패했습니다. 폴더의 쓰기 권한과 디스크 공간을 확인하세요.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize, Clone)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone)]
pub struct Update {
    pub tag: String,
    asset: Asset,
}

fn client() -> Result<Client> {
    Client::builder()
        .user_agent(concat!("Keyfolio/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 5
                && matches!(
                    attempt.url().host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| CHECK)
}

fn latest() -> Result<Release> {
    let mut bytes = Vec::new();
    let res = client()?
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .timeout(Duration::from_secs(12))
        .send()
        .map_err(|_| CHECK)?;
    if !res.status().is_success() {
        return Err(CHECK);
    }
    res.take(1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| CHECK)?;
    serde_json::from_slice(&bytes).map_err(|_| CHECK)
}

// 배포 태그 vX.Y.Z-build.N은 같은 버전으로 다시 빌드한 정식 릴리스다.
fn version(tag: &str) -> Option<(Version, u64)> {
    let text = tag.strip_prefix('v')?;
    let (base, build) = match text.split_once("-build.") {
        Some((base, n)) if n.bytes().all(|c| c.is_ascii_digit()) => (base, n.parse().ok()?),
        _ => (text, 0),
    };
    let v = Version::parse(base).ok()?;
    (v.pre.is_empty() && v.build.is_empty()).then_some((v, build))
}

fn select(release: Release, platform: &str, current: (Version, u64)) -> Result<Option<Update>> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let next = version(&release.tag_name).ok_or(CHECK)?;
    if next <= current {
        return Ok(None);
    }
    let name = format!("Keyfolio-v{}-{platform}.zip", next.0);
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .ok_or(CHECK)?;
    if !(1..=MAX_ZIP).contains(&asset.size)
        || !asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(INVALID);
    }
    Ok(Some(Update {
        tag: release.tag_name,
        asset,
    }))
}

pub fn check() -> Result<Option<Update>> {
    let platform = if cfg!(target_os = "macos") {
        "macos-universal"
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        "windows-x64"
    } else {
        return Err(CHECK);
    };
    let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|_| CHECK)?;
    let build = option_env!("KEYFOLIO_BUILD_NUMBER")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    select(latest()?, platform, (current, build))
}

fn verify(asset: &Asset, bytes: &[u8]) -> Result<()> {
    let hash = digest(&SHA256, bytes);
    let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if bytes.len() as u64 != asset.size
        || !asset
            .digest
            .as_deref()
            .and_then(|v| v.strip_prefix("sha256:"))
            .is_some_and(|v| v.eq_ignore_ascii_case(&hex))
    {
        return Err(INVALID);
    }
    Ok(())
}

fn download(update: &Update) -> Result<Vec<u8>> {
    let url = format!(
        "https://github.com/{REPO}/releases/download/{}/{}",
        update.tag, update.asset.name
    );
    let response = client()?
        .get(url)
        .timeout(Duration::from_secs(180))
        .send()
        .map_err(|_| DOWNLOAD)?;
    if !response.status().is_success() {
        return Err(DOWNLOAD);
    }
    let mut bytes = Vec::with_capacity(update.asset.size as usize);
    response
        .take(update.asset.size + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| DOWNLOAD)?;
    verify(&update.asset, &bytes)?;
    Ok(bytes)
}

// ZIP 안의 경로를 파일 시스템 경로로 사용하지 않는다. 패키지에 속하는 파일만 새로 쓴다.
fn extract(bytes: &[u8], name: &str, dir: &Path, mac: bool) -> Result<PathBuf> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    let mut copy = |source: &str, to: &Path| -> Result<()> {
        let mut file = archive.by_name(source).map_err(|_| INVALID)?;
        let size = file.size();
        if !file.is_file() || !(1..=256 * 1024 * 1024).contains(&size) {
            return Err(INVALID);
        }
        fs::create_dir_all(to.parent().ok_or(INSTALL)?).map_err(|_| INSTALL)?;
        let mut out = fs::File::create_new(to).map_err(|_| INSTALL)?;
        if io::copy(&mut file.by_ref().take(size + 1), &mut out).map_err(|_| INVALID)? != size {
            return Err(INVALID);
        }
        out.sync_all().map_err(|_| INSTALL)
    };
    if mac {
        let app = dir.join("Keyfolio.app");
        for path in [
            "MacOS/keyfolio",
            "Info.plist",
            "Resources/Keyfolio.icns",
            "Resources/Pretendard-LICENSE.txt",
            "_CodeSignature/CodeResources",
        ] {
            copy(
                &format!("Keyfolio.app/Contents/{path}"),
                &app.join("Contents").join(path),
            )?;
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                app.join("Contents/MacOS/keyfolio"),
                fs::Permissions::from_mode(0o755),
            )
            .map_err(|_| INSTALL)?;
            if !Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict", "--all-architectures"])
                .arg(&app)
                .status()
                .is_ok_and(|s| s.success())
            {
                return Err(INVALID);
            }
        }
        Ok(app)
    } else {
        let exe = dir.join("keyfolio.exe");
        copy(
            &format!("{}/keyfolio.exe", name.trim_end_matches(".zip")),
            &exe,
        )?;
        Ok(exe)
    }
}

pub struct Staged {
    dir: TempDir,
    target: PathBuf,
    next: PathBuf,
}

pub fn prepare(update: Update) -> Result<Staged> {
    let exe = std::env::current_exe().map_err(|_| INSTALL)?;
    let target = if cfg!(target_os = "macos") {
        let app = exe.ancestors().nth(3).ok_or(INSTALL)?;
        if !exe.ends_with("Contents/MacOS/keyfolio") || app.extension().is_none_or(|v| v != "app") {
            return Err(INSTALL);
        }
        app.to_owned()
    } else {
        exe
    };
    let dir = tempfile::Builder::new()
        .prefix(".keyfolio-update-")
        .tempdir_in(target.parent().ok_or(INSTALL)?)
        .map_err(|_| INSTALL)?;
    let bytes = download(&update)?;
    let next = extract(
        &bytes,
        &update.asset.name,
        dir.path(),
        cfg!(target_os = "macos"),
    )?;
    Ok(Staged { dir, target, next })
}

impl Staged {
    // eframe과 SQLite가 종료된 뒤에만 교체한다. Windows는 실행 중인 이전 파일을 삭제할 수 없다.
    fn swap(&self, launch: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        let previous = if cfg!(windows) {
            self.target.with_extension("exe.previous")
        } else {
            self.dir.path().join("previous.app")
        };
        fs::rename(&self.target, &previous)?;
        if let Err(e) = fs::rename(&self.next, &self.target) {
            fs::rename(previous, &self.target)?;
            return Err(e);
        }
        if let Err(e) = launch(&self.target) {
            fs::rename(&self.target, &self.next)?;
            fs::rename(previous, &self.target)?;
            return Err(e);
        }
        Ok(())
    }

    pub fn restart(self) {
        let launch = |path: &Path| {
            let exe = if cfg!(target_os = "macos") {
                path.join("Contents/MacOS/keyfolio")
            } else {
                path.to_owned()
            };
            Command::new(exe).spawn().map(|_| ())
        };
        if self.swap(launch).is_err() {
            // 복구 중에도 파일 시스템 오류가 난 경우 이전 번들을 임시 폴더와 함께 지우지 않는다.
            if self.dir.path().join("previous.app").exists() {
                let _ = self.dir.keep();
            }
            rfd::MessageDialog::new()
                .set_title("Keyfolio")
                .set_level(rfd::MessageLevel::Error)
                .set_description(crate::i18n::tr(INSTALL))
                .show();
            let _ = launch(&self.target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn asset() -> Asset {
        Asset {
            name: "Keyfolio-v1.0.0-windows-x64.zip".into(),
            size: 3,
            digest: Some(
                "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            ),
        }
    }

    #[test]
    fn release_selection_handles_rebuilds_and_platforms() {
        let release = || Release {
            tag_name: "v1.0.0-build.12".into(),
            draft: false,
            prerelease: false,
            assets: vec![asset()],
        };
        let current = version("v1.0.0-build.11").unwrap();
        assert!(
            select(release(), "windows-x64", current.clone())
                .unwrap()
                .is_some()
        );
        assert!(select(release(), "macos-universal", current.clone()).is_err());
        let mut unpublished = release();
        unpublished.prerelease = true;
        assert!(
            select(unpublished, "windows-x64", current)
                .unwrap()
                .is_none()
        );
        for tag in ["v1.0.0-build.12", "v1.0.0-build.13", "v1.1.0"] {
            assert!(
                select(release(), "windows-x64", version(tag).unwrap())
                    .unwrap()
                    .is_none()
            );
        }
        for tag in ["v1.0.0-rc.1", "v1.0.0-build.xyz", "v1.0.0/extra", "1.0.0"] {
            assert!(version(tag).is_none());
        }
    }

    #[test]
    fn rejects_missing_digest_modified_and_short_downloads() {
        let mut file = asset();
        assert!(verify(&file, b"abc").is_ok());
        assert!(verify(&file, b"abd").is_err());
        file.size = 4;
        assert!(verify(&file, b"abc").is_err());
        file.size = 3;
        file.digest = None;
        assert!(verify(&file, b"abc").is_err());
    }

    #[test]
    fn swap_restarts_or_restores_and_leaves_portable_data_alone() {
        for failure in [0, 1, 2] {
            let root = tempfile::tempdir().unwrap();
            let target = root.path().join("keyfolio.exe");
            let db = root.path().join("data/collection.sqlite3");
            fs::create_dir(root.path().join("data")).unwrap();
            fs::write(&db, b"original").unwrap();
            fs::write(&target, b"old").unwrap();
            let dir = tempfile::tempdir_in(root.path()).unwrap();
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in [
                "Keyfolio-v1.0.0-windows-x64/keyfolio.exe",
                "../data/collection.sqlite3",
            ] {
                writer
                    .start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(b"new").unwrap();
            }
            let bytes = writer.finish().unwrap().into_inner();
            let next = extract(&bytes, &asset().name, dir.path(), false).unwrap();
            if failure == 1 {
                fs::remove_file(&next).unwrap();
            }
            let stage = Staged {
                target: target.clone(),
                dir,
                next,
            };
            let result = stage.swap(|path| {
                assert_eq!(fs::read(path)?, b"new");
                if failure == 2 {
                    return Err(io::Error::other("test launch failure"));
                }
                Ok(())
            });
            assert_eq!(result.is_ok(), failure == 0);
            assert_eq!(
                fs::read(&target).unwrap(),
                if failure == 0 { b"new" } else { b"old" }
            );
            assert_eq!(fs::read(&db).unwrap(), b"original");
        }
    }

    #[test]
    #[cfg(windows)]
    fn windows_swaps_a_running_executable_and_launches_its_replacement() {
        use std::process::Stdio;
        if std::env::var_os("KEYFOLIO_TEST_HOLD").is_some() {
            let _ = io::stdin().read_exact(&mut [0]);
            return;
        }
        // 테스트 실행 파일의 복사본만으로 Windows 실행 중 잠금과 재시작을 확인한다.
        let root = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir_in(root.path()).unwrap();
        let target = root.path().join("keyfolio.exe");
        let next = dir.path().join("keyfolio.exe");
        fs::copy(std::env::current_exe().unwrap(), &target).unwrap();
        fs::copy(&target, &next).unwrap();
        let mut child = Command::new(&target)
            .arg("windows_swaps_a_running_executable_and_launches_its_replacement")
            .env("KEYFOLIO_TEST_HOLD", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let staged = Staged { dir, target, next };
        let result = staged.swap(|path| {
            let status = Command::new(path)
                .arg("--list")
                .stdout(Stdio::null())
                .status()?;
            assert!(status.success());
            Ok(())
        });
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        result.unwrap();
        assert!(root.path().join("keyfolio.exe.previous").is_file());
    }

    #[test]
    #[ignore = "실제 GitHub 릴리스 파일을 다운로드하고 임시 폴더에서만 검증"]
    fn published_packages_verify_without_installing() {
        for (platform, mac) in [("windows-x64", false), ("macos-universal", true)] {
            let update = select(latest().unwrap(), platform, version("v0.0.0").unwrap())
                .unwrap()
                .unwrap();
            let bytes = download(&update).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let artifact = extract(&bytes, &update.asset.name, dir.path(), mac).unwrap();
            assert!(artifact.exists());
        }
    }
}
