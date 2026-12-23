//! Lets the server compile before the dashboard has been built.
fn main() {
    let dist = std::path::Path::new("../dashboard/dist");
    let _ = std::fs::create_dir_all(dist);
    println!("cargo:rerun-if-changed=../dashboard/dist");
}
