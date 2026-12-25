// SPDX-License-Identifier: MIT
//! Debugging aid: render the palette icons of all layers into target/icons.png
//! (`cargo run -p rmg-driver --example icons`).
fn main() {
    rmg_driver::install();
    let Ok(m) = rmg_core::Magic::start(&["-d", "RMG", "-noconsole", "-T", "scmos"]) else {
        return;
    };
    let names = m
        .eval("concat {errors labels subcell} [tech layer *]")
        .map(|r| r.result)
        .unwrap_or_default();
    let names: Vec<String> = names.split_whitespace().map(String::from).collect();
    let size = 32usize;
    let cols = 12usize;
    let rows = names.len().div_ceil(cols);
    let mut sheet =
        rmg_driver::surface::Surface::new(cols * (size + 4), rows * (size + 4), [255, 255, 255]);
    for (k, n) in names.iter().enumerate() {
        let n2 = n.clone();
        let Ok(Some(px)) = m.run(move || rmg_driver::layer_icon(&n2, 32, false)) else {
            continue;
        };
        let (ox, oy) = ((k % cols) * (size + 4) + 2, (k / cols) * (size + 4) + 2);
        for y in 0..size {
            for x in 0..size {
                let s = (y * size + x) * 3;
                let d = ((oy + y) * sheet.w + ox + x) * 3;
                if let (Some(src), true) = (px.get(s..s + 3), d + 3 <= sheet.px.len()) {
                    sheet.px[d..d + 3].copy_from_slice(src);
                }
            }
        }
    }
    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/icons.png");
    let _ = std::fs::write(&out, sheet.to_png());
    println!("{} icons -> {}", names.len(), out.display());
}
