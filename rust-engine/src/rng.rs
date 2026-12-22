//! Bit-exact ports of `seedrandom` (ARC4) and `seedrandom.alea` (Johannes Baagøe),
//! plus `engine/src/utils.ts::shuffle` (including JS lexicographical `Array.prototype.sort()`).

use std::collections::HashMap;

/// Exact port of `seedrandom(seed)` (ARC4) from `seedrandom@3.0.5`.
#[derive(Clone, Debug)]
pub struct SeedRandom {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl SeedRandom {
    pub fn new(seed: &str) -> Self {
        let mut key: Vec<u8> = Vec::new();
        mixkey(seed, &mut key);
        if key.is_empty() {
            key.push(0);
        }
        let mut s = [0u8; 256];
        for (idx, slot) in s.iter_mut().enumerate() {
            *slot = idx as u8;
        }
        let keylen = key.len();
        let mut j: u8 = 0;
        for i in 0..256 {
            let t = s[i];
            j = j.wrapping_add(key[i % keylen]).wrapping_add(t);
            s[i] = s[j as usize];
            s[j as usize] = t;
        }
        let mut rng = Self { s, i: 0, j: 0 };
        // RC4-drop[256]
        let _ = rng.g(256);
        rng
    }

    fn g(&mut self, mut count: usize) -> f64 {
        let mut r: f64 = 0.0;
        let mut i = self.i;
        let mut j = self.j;
        while count > 0 {
            count -= 1;
            i = i.wrapping_add(1);
            let t = self.s[i as usize];
            j = j.wrapping_add(t);
            let sj = self.s[j as usize];
            self.s[i as usize] = sj;
            self.s[j as usize] = t;
            let out = self.s[sj.wrapping_add(t) as usize];
            r = r * 256.0 + (out as f64);
        }
        self.i = i;
        self.j = j;
        r
    }

    /// Exact port of `prng()` returning IEEE-754 f64 in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        const WIDTH: f64 = 256.0;
        const STARTDENOM: f64 = 281474976710656.0; // 256^6 = 2^48
        const SIGNIFICANCE: f64 = 4503599627370496.0; // 2^52
        const OVERFLOW: f64 = 9007199254740992.0; // 2^53

        let mut n = self.g(6);
        let mut d = STARTDENOM;
        let mut x: u32 = 0;
        while n < SIGNIFICANCE {
            n = (n + x as f64) * WIDTH;
            d *= WIDTH;
            x = self.g(1) as u32;
        }
        while n >= OVERFLOW {
            n /= 2.0;
            d /= 2.0;
            x >>= 1;
        }
        (n + x as f64) / d
    }

    /// Matches JS `rng() + ''` for `[0, 1)` doubles.
    pub fn next_seed_string(&mut self) -> String {
        js_f64_to_string(self.next_f64())
    }
}

fn mixkey(seed: &str, key: &mut Vec<u8>) {
    // JS iterates UTF-16 code units via charCodeAt.
    let mut smear: u32 = 0;
    for (j, unit) in seed.encode_utf16().enumerate() {
        let idx = j & 255;
        let prev = if idx < key.len() { key[idx] as u32 } else { 0 };
        smear ^= prev.wrapping_mul(19);
        let val = (smear.wrapping_add(unit as u32) & 255) as u8;
        if idx < key.len() {
            key[idx] = val;
        } else {
            key.push(val);
        }
    }
}

/// Format an f64 in `[0, 1)` the same way ECMAScript `Number.prototype.toString()` does.
pub fn js_f64_to_string(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    if x.abs() < 1e-6 {
        // V8 formats e.g. 1.23456e-7 with lowercase e- (no leading zero in exponent).
        let s = format!("{:e}", x);
        // Rust's {:e} produces "1.23456e-7" which already matches V8 for normal small floats!
        return s;
    }
    format!("{}", x)
}

/// Exact port of `seedrandom.alea(seed)` from `seedrandom@3.0.5/lib/alea.js`.
#[derive(Clone, Debug)]
pub struct Alea {
    c: f64,
    s0: f64,
    s1: f64,
    s2: f64,
}

struct Mash {
    n: f64,
}

impl Mash {
    fn new() -> Self {
        Self {
            n: 0xefc8249du32 as f64,
        }
    }

    fn mash(&mut self, data: &str) -> f64 {
        for unit in data.encode_utf16() {
            self.n += unit as f64;
            let mut h = 0.02519603282416938 * self.n;
            self.n = js_to_uint32(h) as f64;
            h -= self.n;
            h *= self.n;
            self.n = js_to_uint32(h) as f64;
            h -= self.n;
            self.n += h * 4294967296.0; // 2^32
        }
        (js_to_uint32(self.n) as f64) * 2.3283064365386963e-10
    }
}

#[inline]
fn js_to_uint32(x: f64) -> u32 {
    if !x.is_finite() || x == 0.0 {
        return 0;
    }
    let int = x.trunc();
    let modulo = int.rem_euclid(4294967296.0);
    modulo as u32
}

#[inline]
fn js_to_int32(x: f64) -> i32 {
    js_to_uint32(x) as i32
}

impl Alea {
    pub fn new(seed: &str) -> Self {
        let mut mash = Mash::new();
        let mut s0 = mash.mash(" ");
        let mut s1 = mash.mash(" ");
        let mut s2 = mash.mash(" ");
        s0 -= mash.mash(seed);
        if s0 < 0.0 {
            s0 += 1.0;
        }
        s1 -= mash.mash(seed);
        if s1 < 0.0 {
            s1 += 1.0;
        }
        s2 -= mash.mash(seed);
        if s2 < 0.0 {
            s2 += 1.0;
        }
        Self { c: 1.0, s0, s1, s2 }
    }

    pub fn next_f64(&mut self) -> f64 {
        let t = 2091639.0 * self.s0 + self.c * 2.3283064365386963e-10;
        self.s0 = self.s1;
        self.s1 = self.s2;
        self.c = js_to_int32(t) as f64;
        self.s2 = t - self.c;
        self.s2
    }

    pub fn int32(&mut self) -> i32 {
        js_to_int32(self.next_f64() * 4294967296.0)
    }
}

/// Exact port of `engine/src/utils.ts::shuffle(array, seed)`.
/// Note: JS `[...reverse.keys()].sort()` sorts keys LEXICOGRAPHICALLY as strings!
pub fn js_shuffle<T: Clone>(array: &[T], seed: &str) -> Vec<T> {
    let mut rng = Alea::new(seed);
    let mut reverse: HashMap<i32, usize> = HashMap::with_capacity(array.len());
    let mut keys: Vec<i32> = Vec::with_capacity(array.len());
    for i in 0..array.len() {
        let mut n = rng.int32();
        while reverse.contains_key(&n) {
            n = rng.int32();
        }
        reverse.insert(n, i);
        keys.push(n);
    }
    keys.sort_by(|a, b| a.to_string().cmp(&b.to_string()));
    keys.into_iter()
        .map(|n| array[reverse[&n]].clone())
        .collect()
}
