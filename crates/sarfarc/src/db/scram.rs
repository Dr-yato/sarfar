//! SCRAM-SHA-256 (RFC 5802, RFC 7677), the client's side, as PostgreSQL
//! speaks it: a proof that this side knows the password, which does not
//! show it, and the server's proof that it does too.
//!
//! Without TLS there is no channel to bind to, so the plain mechanism is
//! asked for, with the flag `n`. What it protects is the password: somebody
//! who reads the exchange can still guess passwords against it, and can read
//! everything that follows (`docs/databases.md`).

use crate::package::sha256::Sha256;

/// The name of the mechanism.
pub const MECHANISM: &str = "SCRAM-SHA-256";
/// The fewest rounds a server may ask for (RFC 7677): a server that asks
/// for one gets a proof that is guessed at once.
const MIN_ROUNDS: u32 = 4096;
/// The most rounds a server may ask for: each costs time here.
const MAX_ROUNDS: u32 = 1_000_000;

/// An HMAC-SHA-256 key: the hash after its inner and its outer block, from
/// which each text's starts.
struct Key {
    inner: Sha256,
    outer: Sha256,
}

impl Key {
    fn new(key: &[u8]) -> Key {
        let mut block = [0u8; 64];
        if key.len() > 64 {
            block[..32].copy_from_slice(&hash(key));
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let start = |pad: u8| {
            let mut hash = Sha256::new();
            hash.update(&block.map(|byte| byte ^ pad));
            hash
        };
        Key {
            inner: start(0x36),
            outer: start(0x5c),
        }
    }

    fn sign(&self, text: &[u8]) -> [u8; 32] {
        let mut inner = self.inner.clone();
        inner.update(text);
        let mut outer = self.outer.clone();
        outer.update(&inner.bytes());
        outer.bytes()
    }
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(bytes);
    hash.bytes()
}

/// `a ^ b`.
fn mixed(a: [u8; 32], b: [u8; 32]) -> [u8; 32] {
    std::array::from_fn(|i| a[i] ^ b[i])
}

/// `Hi`, which is PBKDF2 with HMAC-SHA-256 and one block.
fn salted(password: &str, salt: &[u8], rounds: u32) -> [u8; 32] {
    let key = Key::new(password.as_bytes());
    let mut last = key.sign(&[salt, &1u32.to_be_bytes()].concat());
    let mut out = last;
    for _ in 1..rounds {
        last = key.sign(&last);
        out = mixed(out, last);
    }
    out
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let word = three
            .iter()
            .chain([0u8, 0].iter())
            .take(3)
            .fold(0u32, |word, byte| word << 8 | u32::from(*byte));
        for i in 0..4 {
            out.push(if i <= three.len() {
                BASE64[(word >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() % 4 != 0 {
        return None;
    }
    let digits = text.trim_end_matches('=');
    let padding = text.len() - digits.len();
    if padding > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for four in digits.as_bytes().chunks(4) {
        let mut word = 0u32;
        for digit in four {
            word = word << 6 | BASE64.iter().position(|b| b == digit)? as u32;
        }
        word <<= 6 * (4 - four.len());
        out.extend_from_slice(&word.to_be_bytes()[1..four.len()]);
    }
    Some(out)
}

/// A text nobody can foresee, for the nonce. The standard library draws 128
/// bits from the system's random numbers for the keys of its hash maps, once
/// for each thread, and counts one of them up for each map. So the hash here
/// has those 128 bits, and is another one at each call.
fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut seed = Sha256::new();
    for _ in 0..8 {
        let state = std::collections::hash_map::RandomState::new();
        seed.update(&state.build_hasher().finish().to_be_bytes());
    }
    to_base64(&seed.bytes()[..24])
}

/// The client's side of one exchange.
pub struct Exchange {
    nonce: String,
    first: String,
}

impl Exchange {
    pub fn start() -> Exchange {
        Exchange::with_nonce(nonce(), "")
    }

    /// PostgreSQL takes the user from the start of the session, so the name
    /// here is empty.
    fn with_nonce(nonce: String, user: &str) -> Exchange {
        Exchange {
            first: format!("n={user},r={nonce}"),
            nonce,
        }
    }

    /// The first message to the server.
    pub fn first(&self) -> String {
        format!("n,,{}", self.first)
    }

    /// The answer to the server's first message, and what the server has to
    /// answer to it, which only one that knows the password can.
    pub fn prove(&self, server: &str, password: &str) -> Result<(String, Expected), &'static str> {
        const BROKEN: &str = "its answer to the password is not SCRAM-SHA-256";
        let mut parts = server.splitn(4, ',');
        let mut part = |name: &str| parts.next()?.strip_prefix(name);
        let nonce = part("r=").ok_or(BROKEN)?;
        let salt = part("s=").and_then(from_base64).ok_or(BROKEN)?;
        let rounds: u32 = part("i=").and_then(|n| n.parse().ok()).ok_or(BROKEN)?;
        if nonce.len() <= self.nonce.len() || !nonce.starts_with(&self.nonce) {
            return Err("it did not repeat the number this side chose for the password's proof");
        }
        if rounds < MIN_ROUNDS {
            return Err("it asks for fewer than 4096 rounds of hashing, which would make the password easy to guess for whoever reads the connection (`scram_iterations` of the server)");
        }
        if rounds > MAX_ROUNDS {
            return Err("it asks for more than 1,000,000 rounds of hashing");
        }
        let salted = Key::new(&salted(password, &salt, rounds));
        let client = salted.sign(b"Client Key");
        // `biws` is `n,,` in base64.
        let last = format!("c=biws,r={nonce}");
        let signed = format!("{},{server},{last}", self.first);
        let proof = mixed(client, Key::new(&hash(&client)).sign(signed.as_bytes()));
        let expected = Key::new(&salted.sign(b"Server Key")).sign(signed.as_bytes());
        Ok((
            format!("{last},p={}", to_base64(&proof)),
            Expected(expected),
        ))
    }
}

/// What a server that knows the password signs its last message with.
pub struct Expected([u8; 32]);

impl Expected {
    pub fn met_by(&self, last: &str) -> bool {
        last.strip_prefix("v=")
            .map(|text| text.split(',').next().unwrap_or(text))
            .and_then(from_base64)
            .and_then(|found| <[u8; 32]>::try_from(found).ok())
            // All of it is compared, whatever differs first.
            .is_some_and(|found| mixed(found, self.0).iter().fold(0, |all, b| all | b) == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exchange_of_rfc_7677() {
        let exchange = Exchange::with_nonce("rOprNGfwEbeRWgbNEkqO".to_string(), "user");
        assert_eq!(exchange.first(), "n,,n=user,r=rOprNGfwEbeRWgbNEkqO");
        let server = "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096";
        let (last, expected) = exchange.prove(server, "pencil").unwrap();
        assert_eq!(
            last,
            "c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,p=dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ="
        );
        assert!(expected.met_by("v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4="));
        for wrong in [
            "",
            "v=",
            "e=other-error",
            "v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G8=",
            "v=AAAA",
        ] {
            assert!(!expected.met_by(wrong), "{wrong}");
        }
    }

    #[test]
    fn a_server_that_does_not_play_by_the_rules_gets_no_proof() {
        let exchange = Exchange::with_nonce("abc".to_string(), "");
        for server in [
            "",
            "r=abcd",
            "r=abcd,s=AAAA",
            "r=abcd,s=AAAA,i=",
            "r=abcd,s=AAAA,i=-1",
            "r=abcd,s=AAAA,i=1",
            "r=abcd,s=AAAA,i=4095",
            "r=abcd,s=AAAA,i=1000001",
            "r=abcd,s=AAAA,i=99999999999",
            "r=abcd,s=A,i=4096",
            "r=abcd,s=,i=4096",
            "r=abcd,s=A===,i=4096",
            "r=abc,s=AAAA,i=4096",
            "r=xabcd,s=AAAA,i=4096",
            "s=AAAA,r=abcd,i=4096",
            "e=other-error",
        ] {
            assert!(exchange.prove(server, "x").is_err(), "{server}");
        }
        assert!(exchange.prove("r=abcd,s=AAAA,i=4096", "x").is_ok());
    }

    #[test]
    fn base64_is_the_one_everybody_writes() {
        for (bytes, text) in [
            (&b"f"[..], "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"\xff\xfe\xfd", "//79"),
        ] {
            assert_eq!(to_base64(bytes), text);
            assert_eq!(from_base64(text).as_deref(), Some(bytes));
        }
    }

    #[test]
    fn two_nonces_differ() {
        assert_ne!(nonce(), nonce());
        assert_eq!(nonce().len(), 32);
    }
}
