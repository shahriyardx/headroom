//! Sign the same base64-encoded Minisign envelopes read by existing installs.
use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign::{PublicKey, PublicKeyBox, SecretKey, SecretKeyBox};
use std::{env, fs};

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let key = fs::read_to_string(args.next().expect("provide an updater key path"))?;
    let key = String::from_utf8(STANDARD.decode(key.trim())?)?;
    let secret = SecretKey::from_box(SecretKeyBox::from_string(&key)?, Some(String::new()))?;
    let public = PublicKey::from_box(PublicKeyBox::from_string(include_str!("updater.pub"))?)?;
    for path in args {
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy();
        let sig = minisign::sign(
            Some(&public),
            &secret,
            fs::File::open(&path)?,
            Some(&name),
            None,
        )?;
        fs::write(format!("{path}.sig"), STANDARD.encode(sig.to_string()))?;
    }
    Ok(())
}
