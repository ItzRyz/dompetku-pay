use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub fn sign(secret: &str, timestamp: i64, body: &str) -> String {
    let mut mac: Hmac<Sha256> = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(format!("{timestamp}.{body}").as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministik_dan_bergantung_pada_secret() {
        assert_eq!(sign("a", 1, "x"), sign("a", 1, "x"));
        assert_ne!(sign("a", 1, "x"), sign("b", 1, "x"));
        assert_ne!(sign("a", 1, "x"), sign("a", 2, "x"));
    }
}
