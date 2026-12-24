//! `migrate!` puts the migrations in the program, and cargo does not notice a new file by itself.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
