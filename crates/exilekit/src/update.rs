// SPDX-License-Identifier: AGPL-3.0-only
//! Brings a newer version: downloads the installer of a release, checks it and starts it. Only ever after a click of the user.
use crate::{program, version::Installer};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// The installer among the files of a release, as packaging/installer.iss names it.
pub const INSTALLER: &str = "exilekit-windows-x64-installer.exe";
/// Where the files of every release are.
pub const FILES: &str = "https://github.com/saitatter/poe2-tools/releases/download/";

/// Whether the installer put this program there. A portable one and a build of the source are replaced by hand.
pub fn installed(program_dir: &Path) -> bool {
    program_dir.join("unins000.exe").is_file() && !program_dir.join(program::PORTABLE).exists()
}

/// Where the installer is kept until it has run.
pub fn folder() -> PathBuf {
    std::env::temp_dir().join("ExileKit update")
}

/// Removes what an update left. The installer that started this program may still be running: then the next start removes it.
pub fn clean_up(folder: &Path) {
    let _ = fs::remove_dir_all(folder);
}

/// Downloads the installer to `folder`. progress: told the bytes so far, and says whether to go on.
pub fn download(installer: &Installer, folder: &Path, progress: impl FnMut(u64) -> bool) -> Result<PathBuf, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .https_only(true)
        .build()
        .new_agent();
    let reply = agent.get(&installer.url).header("User-Agent", "exilekit").call().map_err(|e| e.to_string())?;
    keep(reply.into_body().into_reader(), installer, folder, progress)
}

/// Writes what is read to `folder`. Only a file with the size and SHA-256 that GitHub gave gets the name of a program.
pub fn keep(mut from: impl Read, installer: &Installer, folder: &Path, mut progress: impl FnMut(u64) -> bool) -> Result<PathBuf, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let (part, whole) = (folder.join("installer.part"), folder.join(INSTALLER));
    let mut write = || {
        let mut file = fs::File::create(&part).map_err(|e| e.to_string())?;
        let (mut hash, mut got, mut buffer) = (Sha256::new(), 0u64, vec![0u8; 64 * 1024]);
        loop {
            let n = from.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            got += n as u64;
            if got > installer.size {
                return Err("the file is larger than GitHub says".to_owned());
            }
            hash.update(&buffer[..n]);
            file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            if !progress(got) {
                return Err("stopped".to_owned());
            }
        }
        if got != installer.size {
            return Err("the download broke off".to_owned());
        }
        let sum: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        if sum != installer.sha256 {
            return Err("the file is not the one GitHub names (its SHA-256 differs)".to_owned());
        }
        file.sync_all().map_err(|e| e.to_string())
    };
    write().and_then(|()| fs::rename(&part, &whole).map_err(|e| e.to_string())).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })?;
    Ok(whole)
}

/// What the installer is started with: no questions, the same folder, and the app opens again at the end.
/// Errors are still shown, such as a file that another program holds.
pub fn arguments(program_dir: &Path) -> [String; 4] {
    ["/SILENT".into(), "/NORESTART".into(), "/UPDATED=1".into(), format!("/DIR={}", program_dir.display())]
}

pub fn start(installer: &Path, program_dir: &Path) -> Result<(), String> {
    Command::new(installer).args(arguments(program_dir)).spawn().map(drop).map_err(|e| e.to_string())
}
