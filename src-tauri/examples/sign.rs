//! Podpis vydání. Klíč leží mimo repozitář, výchozí místo je ~/.config/suplik/podpis.key.
//! `cargo run --example sign -- novy` vytvoří klíč, `… -- SOUBOR` vytvoří SOUBOR.sig.
use ed25519_dalek::{Signer, SigningKey};
use suplik::update::{hex, unhex, verify};
fn main() {
    let arg = std::env::args().nth(1).expect("novy, nebo soubor k podpisu");
    let file = std::env::var("SUPLIK_KLIC").map(Into::into).unwrap_or_else(|_| std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/suplik/podpis.key"));
    if arg == "novy" {
        assert!(!file.exists(), "Klíč už existuje: {}", file.display());
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::{io::Write, os::unix::fs::OpenOptionsExt};
            std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file).unwrap().write_all(hex(&seed).as_bytes()).unwrap();
        }
        println!("{}", hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes())); // jen veřejná část
        return;
    }
    let key = SigningKey::from_bytes(&unhex(&std::fs::read_to_string(&file).expect("chybí podpisový klíč")).expect("vadný klíč"));
    let data = std::fs::read(&arg).unwrap();
    let sig = hex(&key.sign(&data).to_bytes());
    verify(&hex(key.verifying_key().as_bytes()), &data, &sig).unwrap();
    assert_eq!(include_str!("../data/podpis.pub").trim(), hex(key.verifying_key().as_bytes()), "klíč nepatří k veřejnému klíči v programu");
    std::fs::write(format!("{arg}.sig"), sig).unwrap();
}
