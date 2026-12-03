use lib::crypto::PrivateKey;
use lib::util::Saveable;
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let name = env::args()
        .nth(1)
        .expect("Please provide a name");
    let base_path = if name.contains('/') || name.contains('\\') {
        PathBuf::from(&name)
    } else {
        PathBuf::from("data").join(&name)
    };
    if let Some(parent) = base_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).unwrap();
    }

    let private_key = PrivateKey::new();
    let public_key = private_key.public_key();
    let base_str = base_path.to_string_lossy();
    let public_key_file = format!("{base_str}.pub.pem");
    let private_key_file = format!("{base_str}.priv.cbor");

    private_key
        .save_to_file(&private_key_file)
        .unwrap();
    public_key
        .save_to_file(&public_key_file)
        .unwrap();
    println!("Generated:\n  {public_key_file}\n  {private_key_file}");
}
