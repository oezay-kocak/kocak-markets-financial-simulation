//! Integer-seeded CPython Random compatibility for the V1 initializer.
//! MT19937 algorithm by Matsumoto/Nishimura; see licenses/MT19937.txt.

#[derive(Clone, Debug)]
pub struct PythonRandom {
    state: [u32; 624],
    index: usize,
}

impl PythonRandom {
    pub fn new(seed: i64) -> Self {
        let magnitude = seed.unsigned_abs();
        let keys = if magnitude >> 32 == 0 {
            vec![magnitude as u32]
        } else {
            vec![magnitude as u32, (magnitude >> 32) as u32]
        };
        Self::from_words(&keys)
    }

    /// CPython integer seed words, least-significant first (e.g. a SHA256 seed).
    pub fn from_words(keys: &[u32]) -> Self {
        assert!(!keys.is_empty());
        let mut rng = Self {
            state: [0; 624],
            index: 624,
        };
        rng.state[0] = 19650218;
        for i in 1..624 {
            rng.state[i] = 1812433253_u32
                .wrapping_mul(rng.state[i - 1] ^ (rng.state[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        let (mut i, mut j) = (1_usize, 0_usize);
        for _ in 0..624.max(keys.len()) {
            rng.state[i] = (rng.state[i]
                ^ (rng.state[i - 1] ^ (rng.state[i - 1] >> 30)).wrapping_mul(1664525))
            .wrapping_add(keys[j])
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                rng.state[0] = rng.state[623];
                i = 1;
            }
            if j >= keys.len() {
                j = 0;
            }
        }
        for _ in 0..623 {
            rng.state[i] = (rng.state[i]
                ^ (rng.state[i - 1] ^ (rng.state[i - 1] >> 30)).wrapping_mul(1566083941))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                rng.state[0] = rng.state[623];
                i = 1;
            }
        }
        rng.state[0] = 0x80000000;
        rng
    }

    pub fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            for i in 0..624 {
                let y = (self.state[i] & 0x80000000) | (self.state[(i + 1) % 624] & 0x7fffffff);
                self.state[i] = self.state[(i + 397) % 624]
                    ^ (y >> 1)
                    ^ if y & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut value = self.state[self.index];
        self.index += 1;
        value ^= value >> 11;
        value ^= (value << 7) & 0x9d2c5680;
        value ^= (value << 15) & 0xefc60000;
        value ^= value >> 18;
        value
    }

    pub fn random(&mut self) -> f64 {
        let a = self.next_u32() >> 5;
        let b = self.next_u32() >> 6;
        ((a as f64) * 67108864.0 + b as f64) / 9007199254740992.0
    }

    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }

    pub fn randbelow(&mut self, n: u32) -> u32 {
        assert!(n > 0);
        let bits = 32 - n.leading_zeros();
        loop {
            let result = self.next_u32() >> (32 - bits);
            if result < n {
                return result;
            }
        }
    }

    pub fn choose<'a, T>(&mut self, values: &'a [T]) -> &'a T {
        &values[self.randbelow(values.len() as u32) as usize]
    }

    pub fn randint(&mut self, low: u32, high: u32) -> u32 {
        low + self.randbelow(high - low + 1)
    }
    pub fn sample_indices(&mut self, n: usize, k: usize) -> Vec<usize> {
        assert!(k <= n);
        let mut set_size = 21_usize;
        if k > 5 {
            let mut power = 1;
            while power < k * 3 {
                power *= 4;
            }
            set_size += power;
        }
        let mut result = Vec::with_capacity(k);
        if n <= set_size {
            let mut pool: Vec<_> = (0..n).collect();
            for i in 0..k {
                let j = self.randbelow((n - i) as u32) as usize;
                result.push(pool[j]);
                pool[j] = pool[n - i - 1];
            }
        } else {
            while result.len() < k {
                let j = self.randbelow(n as u32) as usize;
                if !result.contains(&j) {
                    result.push(j);
                }
            }
        }
        result
    }
    pub fn log_normal(&mut self, mu: f64, sigma: f64) -> f64 {
        let magic = 4.0 * (-0.5_f64).exp() / 2.0_f64.sqrt();
        loop {
            let u1 = self.random();
            let u2 = 1.0 - self.random();
            let z = magic * (u1 - 0.5) / u2;
            if z * z / 4.0 <= -u2.ln() {
                return (mu + z * sigma).exp();
            }
        }
    }
}

/// V1's round(price, 2), including binary halfway cases such as 2.675.
/// Used for V1's positive initial share [18,145] and crypto [12,180] prices.
pub fn round_price(value: f64) -> f64 {
    assert!(value.is_finite() && value >= 0.0 && value <= 1_000_000.0);
    if value == 0.0 {
        return value;
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023 - 52;
    let mantissa = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let numerator = (mantissa as u128) * 100;
    let cents = if exponent >= 0 {
        numerator << exponent
    } else if -exponent >= 128 {
        0
    } else {
        let shift = (-exponent) as u32;
        let integral = numerator >> shift;
        let remainder = numerator & ((1_u128 << shift) - 1);
        let half = 1_u128 << (shift - 1);
        integral + u128::from(remainder > half || (remainder == half && integral & 1 != 0))
    };
    cents as f64 / 100.0
}

impl serde::Serialize for PythonRandom {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&(self.state.as_slice(), self.index), s)
    }
}
impl<'de> serde::Deserialize<'de> for PythonRandom {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (state, index): (Vec<u32>, usize) = serde::Deserialize::deserialize(d)?;
        if state.len() != 624 || index > 624 || state.iter().all(|v| *v == 0) {
            return Err(serde::de::Error::custom("Ungültiger Zufallszustand."));
        }
        Ok(Self {
            state: state.try_into().unwrap(),
            index,
        })
    }
}
