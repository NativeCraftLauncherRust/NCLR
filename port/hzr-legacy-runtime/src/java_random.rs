//! Exact `java.util.Random` (48-bit LCG) used by Minecraft 1.12.2.
//!
//! Minecraft 1.12.2 creates every world, chunk, loot and mob random from this
//! generator, so the runtime keeps a bit-faithful copy instead of using a
//! platform RNG. Formulas mirror OpenJDK 8 `Random.java`.

const MULTIPLIER: i64 = 0x5DEECE66D;
const ADDEND: i64 = 0xB;
const MASK: i64 = (1i64 << 48) - 1;

#[derive(Debug, Clone, PartialEq)]
pub struct JavaRandom {
    seed: i64,
    have_next_gaussian: bool,
    next_gaussian: f64,
}

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        let mut random = Self {
            seed: 0,
            have_next_gaussian: false,
            next_gaussian: 0.0,
        };
        random.set_seed(seed);
        random
    }

    /// `Random.setSeed`: scrambles with the LCG multiplier and truncates to 48 bits.
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = (seed ^ MULTIPLIER) & MASK;
        self.have_next_gaussian = false;
    }

    /// `Random.next(int bits)`.
    pub fn next(&mut self, bits: u32) -> i32 {
        debug_assert!(bits <= 32);
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// `Random.nextInt()`.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// `Random.nextInt(bound)`, including the power-of-two fast path and the
    /// rejection loop used for every other bound.
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        if bound & (bound - 1) == 0 {
            return ((bound as i64).wrapping_mul(self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            // Signed overflow guard identical to the JDK loop condition.
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }

    /// `Random.nextLong()`.
    pub fn next_long(&mut self) -> i64 {
        let high = self.next(32) as i64;
        let low = self.next(32) as i64;
        (high << 32).wrapping_add(low)
    }

    /// `Random.nextBoolean()`.
    pub fn next_bool(&mut self) -> bool {
        self.next(1) != 0
    }

    /// `Random.nextFloat()` in `[0, 1)`.
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1u32 << 24) as f32
    }

    /// `Random.nextDouble()` in `[0, 1)`.
    pub fn next_double(&mut self) -> f64 {
        let high = self.next(26) as i64;
        let low = self.next(27) as i64;
        (((high << 27).wrapping_add(low)) as f64) * (1.0 / (1u64 << 53) as f64)
    }

    /// `Random.nextGaussian()`.
    pub fn next_gaussian(&mut self) -> f64 {
        if self.have_next_gaussian {
            self.have_next_gaussian = false;
            return self.next_gaussian;
        }
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                let multiplier = (-2.0 * s.ln() / s).sqrt();
                self.next_gaussian = v2 * multiplier;
                self.have_next_gaussian = true;
                return v1 * multiplier;
            }
        }
    }

    /// `MathHelper.getInt(Random, min, max)` as used throughout 1.12.2.
    pub fn next_int_range(&mut self, min: i32, max: i32) -> i32 {
        if max <= min {
            return min;
        }
        min + self.next_int_bound(max - min + 1)
    }

    /// Convenience for the many `nextDouble() * scale + offset` calls in worldgen.
    pub fn next_f64_range(&mut self, min: f64, max: f64) -> f64 {
        min + self.next_double() * (max - min)
    }
}

/// `MathHelper.getPositionRandom(Vec3i)` from 1.12.2.
///
/// The hash is intentionally the vanilla one: blocks such as leaves and
/// ores seed their per-position choices from the block coordinate only.
pub fn position_random(x: i32, y: i32, z: i32) -> i64 {
    let mut value = (x as i64).wrapping_mul(3_129_871i64)
        ^ (z as i64).wrapping_mul(116_129_781i64)
        ^ (y as i64);
    value = value
        .wrapping_mul(value)
        .wrapping_mul(42_317_861i64)
        .wrapping_add(value.wrapping_mul(11i64));
    value >> 16
}

#[cfg(test)]
mod tests {
    use super::JavaRandom;

    #[test]
    fn openjdk_reference_sequence() {
        // Values from a Java 8 `new Random(42)` probe.
        let mut random = JavaRandom::new(42);
        assert_eq!(random.next_int(), -1170105035);
        assert_eq!(random.next_int(), 234785527);
        assert_eq!(random.next_int_bound(100), 48);
        assert_eq!(random.next_int_bound(16), 0);
        assert_eq!(random.next_long(), 5694868678511409995);
        assert_eq!(random.next_bool(), false);
        assert_eq!(random.next_float().to_bits(), 1_060_449_413);
        assert_eq!(random.next_double().to_bits(), 4_604_169_951_567_874_148);
    }

    #[test]
    fn gaussian_cache_and_reset() {
        let mut random = JavaRandom::new(7);
        let first = random.next_gaussian();
        let second = random.next_gaussian();
        assert_eq!(first.to_bits(), 4_605_788_158_990_396_920);
        assert_eq!(second.to_bits(), 4_606_397_677_182_215_210);
        random.set_seed(7);
        assert_eq!(random.next_gaussian().to_bits(), first.to_bits());
    }

    #[test]
    fn world_seed_reproduces_chunk_decisions() {
        let picks = |seed: i64| {
            let mut random = JavaRandom::new(seed);
            (0..8).map(|_| random.next_int_bound(16)).collect::<Vec<_>>()
        };
        assert_eq!(picks(0), picks(0));
        assert_ne!(picks(0), picks(1));
    }
}
