// Rebuild when a migration is added or changed: `sqlx::migrate!()` embeds the
// files in the binary at compile time, and cargo wouldn't notice otherwise.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
