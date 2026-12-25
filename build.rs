use std::path::Path;
fn main() {
    println!("cargo:rerun-if-changed=native/av.c");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    let dir = std::env::var("FFMPEG_DIR").unwrap_or_else(|_| {
        ["/opt/homebrew/opt/ffmpeg", "/usr/local/opt/ffmpeg", "/usr"].iter().find(|p| Path::new(&format!("{p}/include/libavcodec")).exists()).unwrap_or(&"/usr").to_string()
    });
    cc::Build::new().file("native/av.c").include(format!("{dir}/include")).opt_level(2).warnings(false).compile("mcav");
    println!("cargo:rustc-link-search=native={dir}/lib");
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("windows/Mediacentrum.ico").set("ProductName", "Mediacentrum").set("FileDescription", "Mediacentrum").compile().expect("pictogram");
    for l in ["avformat", "avcodec", "avutil", "swscale", "swresample"] {
        println!("cargo:rustc-link-lib=dylib={l}");
    }
}
