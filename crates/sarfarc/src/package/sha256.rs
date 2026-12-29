//! SHA-256 (FIPS 180-4), written here for `sarfar.lock` (v0.59) rather
//! than taken from a crate: the lock only needs a well-known hash of a few
//! files, and the workspace has no hashing dependency.
//!
//! The lock uses it to notice that a dependency changed. It is not a
//! signature: whoever can change a dependency can change the lock beside
//! it, so a matching hash says the files are the ones last locked, not who
//! wrote them.

/// The round constants, sixteen rounds a row.
const K: [[u32; 16]; 4] = [
    [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174,
    ],
    [
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc,
        0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967,
    ],
    [
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e,
        0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624,
        0xf40e3585, 0x106aa070,
    ],
    [
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
        0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb,
        0xbef9a3f7, 0xc67178f2,
    ],
];

const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// A SHA-256 computation fed in pieces. Cloning one keeps what was fed so
/// far, which a keyed hash uses to start from its key each time.
#[derive(Clone)]
pub(crate) struct Sha256 {
    state: [u32; 8],
    /// Bytes not yet making a whole 64-byte block: the first `held` of
    /// these.
    pending: [u8; 64],
    held: usize,
    /// Bytes fed so far.
    length: u64,
}

impl Sha256 {
    pub fn new() -> Sha256 {
        Sha256 {
            state: H0,
            pending: [0; 64],
            held: 0,
            length: 0,
        }
    }

    pub fn update(&mut self, mut bytes: &[u8]) {
        self.length = self.length.wrapping_add(bytes.len() as u64);
        if self.held > 0 {
            let take = (64 - self.held).min(bytes.len());
            self.pending[self.held..self.held + take].copy_from_slice(&bytes[..take]);
            self.held += take;
            bytes = &bytes[take..];
            if self.held < 64 {
                return;
            }
            compress(&mut self.state, &self.pending);
            self.held = 0;
        }
        // Whole blocks are read where they are, without a copy.
        let (blocks, rest) = bytes.split_at(bytes.len() & !63);
        compress(&mut self.state, blocks);
        self.pending[..rest.len()].copy_from_slice(rest);
        self.held = rest.len();
    }

    /// The digest, as its 32 bytes.
    pub fn bytes(mut self) -> [u8; 32] {
        let bits = self.length.wrapping_mul(8);
        // A one bit, zeros up to 56 bytes of a block, the length in bits.
        let mut tail = [0u8; 128];
        tail[..self.held].copy_from_slice(&self.pending[..self.held]);
        tail[self.held] = 0x80;
        let end = if self.held < 56 { 64 } else { 128 };
        tail[end - 8..end].copy_from_slice(&bits.to_be_bytes());
        compress(&mut self.state, &tail[..end]);
        let mut out = [0; 32];
        for (four, word) in out.chunks_exact_mut(4).zip(self.state) {
            four.copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    /// The digest, as 64 lowercase hexadecimal digits.
    pub fn hex(self) -> String {
        hex(&self.bytes())
    }
}

/// Take the 64-byte blocks of `blocks` into `state`.
///
/// The rounds are written out sixteen at a time, so that the eight working
/// words change names instead of places, and the message schedule is kept
/// as its last sixteen words, each made when its round needs it.
fn compress(state: &mut [u32; 8], blocks: &[u8]) {
    /// A round, for the words as named here: it leaves the next round's `e`
    /// in `$d` and its `a` in `$h`. `$bc` holds `b ^ c` and becomes `a ^ b`,
    /// the `b ^ c` of the next round, which saves half of `maj`. The nested
    /// rotations are Σ1(e) (6, 11, 25) and Σ0(a) (2, 13, 22).
    macro_rules! round {
        ($a:ident $b:ident $c:ident $d:ident $e:ident $f:ident $g:ident $h:ident $bc:ident, $k:expr, $w:expr) => {
            let s1 = (($e.rotate_right(14) ^ $e).rotate_right(5) ^ $e).rotate_right(6);
            $h = $h
                .wrapping_add($k)
                .wrapping_add($w)
                .wrapping_add($g ^ ($e & ($f ^ $g)))
                .wrapping_add(s1);
            $d = $d.wrapping_add($h);
            let ab = $a ^ $b;
            let s0 = (($a.rotate_right(9) ^ $a).rotate_right(11) ^ $a).rotate_right(2);
            $h = $h.wrapping_add($b ^ ($bc & ab)).wrapping_add(s0);
            $bc = ab;
        };
    }
    /// Sixteen rounds with the constants `$k`; `$w!(i)` is round `i`'s word.
    macro_rules! sixteen {
        ($a:ident $b:ident $c:ident $d:ident $e:ident $f:ident $g:ident $h:ident $bc:ident, $k:ident, $w:ident) => {
            round!($a $b $c $d $e $f $g $h $bc, $k[0], $w!(0));
            round!($h $a $b $c $d $e $f $g $bc, $k[1], $w!(1));
            round!($g $h $a $b $c $d $e $f $bc, $k[2], $w!(2));
            round!($f $g $h $a $b $c $d $e $bc, $k[3], $w!(3));
            round!($e $f $g $h $a $b $c $d $bc, $k[4], $w!(4));
            round!($d $e $f $g $h $a $b $c $bc, $k[5], $w!(5));
            round!($c $d $e $f $g $h $a $b $bc, $k[6], $w!(6));
            round!($b $c $d $e $f $g $h $a $bc, $k[7], $w!(7));
            round!($a $b $c $d $e $f $g $h $bc, $k[8], $w!(8));
            round!($h $a $b $c $d $e $f $g $bc, $k[9], $w!(9));
            round!($g $h $a $b $c $d $e $f $bc, $k[10], $w!(10));
            round!($f $g $h $a $b $c $d $e $bc, $k[11], $w!(11));
            round!($e $f $g $h $a $b $c $d $bc, $k[12], $w!(12));
            round!($d $e $f $g $h $a $b $c $bc, $k[13], $w!(13));
            round!($c $d $e $f $g $h $a $b $bc, $k[14], $w!(14));
            round!($b $c $d $e $f $g $h $a $bc, $k[15], $w!(15));
        };
    }
    let [first, rest @ ..] = &K;
    debug_assert_eq!(blocks.len() % 64, 0);
    for block in blocks.chunks_exact(64) {
        let mut w = [0u32; 16];
        for (word, four) in w.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes([four[0], four[1], four[2], four[3]]);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        let mut bc = b ^ c;
        macro_rules! message {
            ($i:expr) => {
                w[$i]
            };
        }
        // Word `t` of the schedule from words `t-16`, `t-15`, `t-7`, `t-2`,
        // in the place of the first of them.
        macro_rules! schedule {
            ($i:expr) => {{
                let (x, y) = (w[($i + 1) & 15], w[($i + 14) & 15]);
                let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
                let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
                w[$i] = w[$i]
                    .wrapping_add(s0)
                    .wrapping_add(w[($i + 9) & 15])
                    .wrapping_add(s1);
                w[$i]
            }};
        }
        sixteen!(a b c d e f g h bc, first, message);
        for k in rest {
            sixteen!(a b c d e f g h bc, k, schedule);
        }
        for (word, add) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *word = word.wrapping_add(add);
        }
    }
}

const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// A digest as lowercase hexadecimal digits, without an allocation.
pub(crate) fn hex_digits(digest: &[u8; 32]) -> [u8; 64] {
    let mut out = [0; 64];
    for (pair, byte) in out.chunks_exact_mut(2).zip(digest) {
        pair[0] = DIGITS[usize::from(byte >> 4)];
        pair[1] = DIGITS[usize::from(byte & 15)];
    }
    out
}

/// Bytes as lowercase hexadecimal digits.
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 15)] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::Sha256;

    /// SHA-256 as FIPS 180-4 writes it down, for comparison: the whole
    /// message padded first, all 64 words of the schedule, and the eight
    /// working words moved each round.
    fn reference(bytes: &[u8]) -> String {
        let mut message = bytes.to_vec();
        message.push(0x80);
        while message.len() % 64 != 56 {
            message.push(0);
        }
        message.extend((bytes.len() as u64 * 8).to_be_bytes());
        let mut hash = super::H0;
        for block in message.chunks(64) {
            let mut w: Vec<u32> = block
                .chunks(4)
                .map(|four| four.iter().fold(0, |word, b| word << 8 | u32::from(*b)))
                .collect();
            for t in 16..64 {
                let (x, y) = (w[t - 15], w[t - 2]);
                let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
                let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
                let sum = [s1, w[t - 7], s0, w[t - 16]];
                w.push(sum.into_iter().fold(0, u32::wrapping_add));
            }
            // a, b, c, d, e, f, g, h.
            let mut v = hash;
            for (word, k) in w.into_iter().zip(super::K.into_iter().flatten()) {
                let [a, b, c, _, e, f, g, h] = v;
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ (!e & g);
                let t1 = [h, s1, ch, k, word];
                let t1 = t1.into_iter().fold(0, u32::wrapping_add);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                v.rotate_right(1);
                v[0] = t1.wrapping_add(s0).wrapping_add(maj);
                v[4] = v[4].wrapping_add(t1);
            }
            for (word, add) in hash.iter_mut().zip(v) {
                *word = word.wrapping_add(add);
            }
        }
        hash.iter().map(|word| format!("{word:08x}")).collect()
    }

    /// `n` bytes with no pattern a block could hide.
    fn noise(n: usize, mut seed: u32) -> Vec<u8> {
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16) as u8
            })
            .collect()
    }

    #[test]
    fn every_length_agrees_with_a_plain_implementation() {
        for n in (0..=200).chain([255, 256, 257, 1000, 4096, 10_007]) {
            for seed in [1, 77] {
                let text = noise(n, seed);
                assert_eq!(digest(&text), reference(&text), "{n} bytes");
            }
        }
        assert_eq!(digest(&[0xff; 200]), reference(&[0xff; 200]));
    }

    #[test]
    fn every_split_agrees_with_a_plain_implementation() {
        // In two pieces at every place, and in three.
        for n in [0, 1, 63, 64, 65, 128, 200] {
            let text = noise(n, 5);
            let whole = reference(&text);
            for at in 0..=n {
                let mut hash = Sha256::new();
                hash.update(&text[..at]);
                // A clone goes on as the first would have.
                let mut other = hash.clone();
                hash.update(&text[at..]);
                assert_eq!(hash.hex(), whole, "{n} bytes split at {at}");
                let middle = at + (n - at) / 2;
                other.update(&text[at..middle]);
                other.update(&[]);
                other.update(&text[middle..]);
                assert_eq!(other.hex(), whole, "{n} bytes split at {at}, {middle}");
            }
        }
    }

    fn digest(bytes: &[u8]) -> String {
        let mut hash = Sha256::new();
        hash.update(bytes);
        hash.hex()
    }

    #[test]
    fn the_standard_test_vectors() {
        assert_eq!(
            digest(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            digest(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // The 896-bit message (added at integration).
        assert_eq!(
            digest(b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"),
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
        );
        assert_eq!(
            digest(&vec![b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn messages_at_the_padding_boundaries() {
        // Added at integration: `n` times `a` around the lengths where the
        // padding needs a second block (55 and 56 bytes, then 119 and 120),
        // and at a whole block. The digests are those of `sha256sum`.
        for (n, expected) in [
            (
                55,
                "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
            ),
            (
                56,
                "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
            ),
            (
                63,
                "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
            ),
            (
                64,
                "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
            ),
            (
                119,
                "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb",
            ),
            (
                120,
                "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c",
            ),
        ] {
            assert_eq!(digest(&vec![b'a'; n]), expected, "{n} bytes");
            let mut hash = Sha256::new();
            hash.update(&vec![b'a'; n]);
            assert_eq!(super::hex_digits(&hash.bytes()), expected.as_bytes());
        }
    }

    #[test]
    fn feeding_in_pieces_gives_the_same_digest() {
        let text: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 251) as u8).collect();
        let whole = digest(&text);
        for split in [0, 1, 55, 56, 63, 64, 65, 127, 128, 999, 1000] {
            let mut hash = Sha256::new();
            hash.update(&text[..split]);
            hash.update(&text[split..]);
            assert_eq!(hash.hex(), whole, "split at {split}");
        }
        let mut bytewise = Sha256::new();
        for byte in &text {
            bytewise.update(std::slice::from_ref(byte));
        }
        assert_eq!(bytewise.hex(), whole);
    }
}
