//! On Windows, give tether.exe its icon and the name Windows shows for it
//! (notifications, the taskbar, Task Manager). On Linux, let GTK find the
//! functions in src/video_memory.rs.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=windows/tether.ico");
    let system = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    if system == "linux" {
        for name in ["vkAllocateMemory", "vkFreeMemory", "vkDestroyDevice"] {
            println!("cargo:rustc-link-arg-bin=tether=-Wl,--export-dynamic-symbol={name}");
        }
    }
    if system != "windows" {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut numbers: Vec<u16> = version.split(['.', '-']).filter_map(|part| part.parse().ok()).take(3).collect();
    numbers.resize(3, 0);
    let numeric = format!("{},{},{},0", numbers[0], numbers[1], numbers[2]);
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let icon = std::path::Path::new(&manifest_dir).join("windows").join("tether.ico");
    let icon = icon.display().to_string().replace('\\', "\\\\");
    let resource = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Tether"
            VALUE "ProductName", "Tether"
            VALUE "FileVersion", "{version}"
            VALUE "ProductVersion", "{version}"
            VALUE "InternalName", "tether"
            VALUE "OriginalFilename", "tether.exe"
            VALUE "LegalCopyright", "AGPL-3.0-only"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("tether.rc");
    std::fs::write(&path, resource).unwrap();
    embed_resource::compile(&path, embed_resource::NONE).manifest_optional().unwrap();
}
