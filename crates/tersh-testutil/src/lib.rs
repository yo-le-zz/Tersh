//! Deterministic random inputs for tests: same seed, same inputs, on every machine.

/// xorshift64* generator.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number in `0..n` (0 when `n` is 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % (n.max(1) as u64)) as usize
    }

    pub fn bytes(&mut self, max: usize) -> Vec<u8> {
        let len = self.below(max + 1);
        (0..len).map(|_| self.next_u64() as u8).collect()
    }

    /// Text mixing the characters parsers usually trip on.
    pub fn text(&mut self, max: usize) -> String {
        const PIECES: &[&str] = &[
            "a",
            "Z",
            "0",
            "9",
            " ",
            "  ",
            "\n",
            "\r\n",
            "\t",
            ":",
            "=",
            "/",
            "\\",
            "\"",
            "'",
            "[",
            "]",
            "{",
            "}",
            ",",
            ".",
            "..",
            "-",
            "_",
            "#",
            "%",
            "*",
            "?",
            "|",
            ";",
            "&",
            "$",
            "(",
            ")",
            "<",
            ">",
            "@",
            "+",
            "é",
            "€",
            "日",
            "🙂",
            "\u{0}",
            "\u{1b}[2J",
            "\u{202e}",
            "-1",
            "1e999",
            "18446744073709551616",
            "true",
            "null",
            "Host ",
            "[[",
            "]]",
            "http://",
        ];
        let len = self.below(max + 1);
        (0..len).map(|_| PIECES[self.below(PIECES.len())]).collect()
    }

    /// A valid input with a few random damages: reaches deeper than pure noise.
    pub fn mutate(&mut self, valid: &str) -> String {
        let mut chars: Vec<char> = valid.chars().collect();
        for _ in 0..=self.below(8) {
            let at = self.below(chars.len() + 1);
            match self.below(4) {
                0 if at < chars.len() => {
                    chars.remove(at);
                }
                1 => {
                    for (i, c) in self.text(3).chars().enumerate() {
                        chars.insert((at + i).min(chars.len()), c);
                    }
                }
                2 => chars.truncate(at),
                _ if at < chars.len() => chars[at] = (self.below(128) as u8) as char,
                _ => {}
            }
        }
        chars.into_iter().collect()
    }
}
