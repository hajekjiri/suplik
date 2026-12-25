//! Co znamená „celý počítač“ na jednotlivých systémech.
#[cfg(windows)]
pub fn whole_computer(_home: &str) -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    use windows::core::HSTRING;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char))
        // 2 = výměnný, 3 = pevný; síťové disky ne, ty si člověk může přidat jako složku
        .filter(|d| matches!(unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) }, 2 | 3)).collect()
}
#[cfg(not(windows))]
pub fn whole_computer(home: &str) -> Vec<String> {
    let mut roots = vec![home.to_string()];
    if cfg!(target_os = "macos") {
        roots.push("/Users/Shared".into());
        for e in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // systémový disk je tu jen jako odkaz, takže ho is_dir vynechá
            if e.file_type().is_ok_and(|t| t.is_dir()) && !name.starts_with('.') && !name.starts_with("com.apple") { roots.push(format!("/Volumes/{name}")) }
        }
    }
    if cfg!(target_os = "linux") {
        // připojené disky a karty: /media/jmeno/DISK, /run/media/jmeno/DISK, /mnt/DISK
        let user = std::env::var("USER").unwrap_or_default();
        for base in [format!("/media/{user}"), format!("/run/media/{user}"), "/mnt".into()] {
            for e in std::fs::read_dir(base).into_iter().flatten().flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) { roots.push(e.path().to_string_lossy().to_string()) }
            }
        }
    }
    roots
}
