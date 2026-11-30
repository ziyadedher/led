//! OTA signing tool.
//!
//! ```text
//! cargo run -p fw-core --example ota_sign -- keygen
//!     prints a new secret seed (keep it in sops: LED_OTA_SIGNING_KEY)
//!     and the public key (build firmware with LED_OTA_PUBKEY=<it>)
//! LED_OTA_SIGNING_KEY=<hex seed> cargo run -p fw-core --example ota_sign -- sign fw-manifest.json
//!     prints the hex signature for fw-manifest.json.sig
//! cargo run -p fw-core --example ota_sign -- verify fw-manifest.json <sig hex> <pubkey hex>
//! ```

use ed25519_dalek::{Signer, SigningKey};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("keygen") => {
            let sk = SigningKey::generate(&mut rand::rngs::OsRng);
            println!("LED_OTA_SIGNING_KEY={}", hex::encode(sk.to_bytes()));
            println!("LED_OTA_PUBKEY={}", hex::encode(sk.verifying_key().to_bytes()));
        }
        Some("sign") => {
            let path = args.get(1).expect("usage: sign <manifest>");
            let seed = std::env::var("LED_OTA_SIGNING_KEY").expect("LED_OTA_SIGNING_KEY not set");
            let seed: [u8; 32] = hex::decode(seed.trim())
                .ok()
                .and_then(|v| v.try_into().ok())
                .expect("LED_OTA_SIGNING_KEY must be 64 hex chars");
            let sk = SigningKey::from_bytes(&seed);
            let bytes = std::fs::read(path).expect("read manifest");
            println!("{}", hex::encode(sk.sign(&bytes).to_bytes()));
        }
        Some("verify") => {
            let (path, sig, pk) = (&args[1], &args[2], &args[3]);
            let key = fw_core::ota::parse_pubkey(pk).expect("bad public key");
            let bytes = std::fs::read(path).expect("read manifest");
            match fw_core::ota::verify_manifest(&bytes, sig, &key) {
                Ok(m) => println!("ok: {m:?}"),
                Err(e) => {
                    eprintln!("rejected: {e:?}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("usage: ota_sign keygen | sign <manifest> | verify <manifest> <sig> <pubkey>");
            std::process::exit(2);
        }
    }
}
