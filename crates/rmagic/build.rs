// SPDX-License-Identifier: MIT
//! Windows: put rMagic's icon and version info into `rmagic.exe` and `rmagic-gui.exe`.
//! `rmagic.ico` holds the images `rmagic --write-iconset` draws.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=rmagic.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("rmagic.ico")
            .set("FileDescription", "rMagic: VLSI layout editor")
            .set("ProductName", "rMagic");
        // without a resource compiler the build still works, only without the icon
        // (package.sh refuses to pack that)
        if let Err(e) = res.compile() {
            println!("cargo:warning=no icon in the .exe: {e}");
        }
    }
}
