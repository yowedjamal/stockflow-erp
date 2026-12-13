fn main() {
    // Re-embed sqlx migrations whenever a migration file is added or edited.
    println!("cargo:rerun-if-changed=migrations");
}
