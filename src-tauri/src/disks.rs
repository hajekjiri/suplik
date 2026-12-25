//! What “the whole computer” means on each system.
#[cfg(windows)]
pub fn whole_computer(_home: &str) -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    use windows::core::HSTRING;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char))
        // 2 = removable, 3 = fixed; no network drives, those can be added as a folder
        .filter(|d| matches!(unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) }, 2 | 3)).collect()
}
#[cfg(not(windows))]
pub fn whole_computer(home: &str) -> Vec<String> {
    let mut roots = vec![home.to_string()];
    if cfg!(target_os = "macos") {
        roots.push("/Users/Shared".into());
        for e in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // the system disk is only a symlink here, so is_dir skips it
            if e.file_type().is_ok_and(|t| t.is_dir()) && !name.starts_with('.') && !name.starts_with("com.apple") { roots.push(format!("/Volumes/{name}")) }
        }
    }
    if cfg!(target_os = "linux") {
        // mounted disks and cards: /media/user/DISK, /run/media/user/DISK, /mnt/DISK
        let user = std::env::var("USER").unwrap_or_default();
        for base in [format!("/media/{user}"), format!("/run/media/{user}"), "/mnt".into()] {
            for e in std::fs::read_dir(base).into_iter().flatten().flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) { roots.push(e.path().to_string_lossy().to_string()) }
            }
        }
    }
    roots
}
