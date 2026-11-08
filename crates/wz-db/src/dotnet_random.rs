//! .NET `System.Random`(시드 지정) 시퀀스 재현.
//!
//! `ParticleRandom` 은 `new Random(seed)` 를 받아 `NextDouble`/`Next(min,max)`
//! 만 쓴다. .NET 6 이후 매개변수 없는 `new Random()` 은 xoshiro 계열로
//! 바뀌었지만, **시드를 주는 생성자는 호환 구현**(`Net5CompatSeedImpl`)을
//! 그대로 쓴다. 그래서 여기서는 .NET Framework 시절의 감산법(subtractive)
//! 생성기를 옮기면 .NET 6/8/10 의 `new Random(seed)` 와 비트 단위로 같아진다.
//!
//! 이 파일은 C# 하네스 `dotnetrandom` 모드가 덤프한 수열
//! (`crates/wz-db/tests/fixtures/dotnet_random.json`)과 대조된다.

/// 시드 지정 .NET `Random` 호환 생성기.
///
/// 수열은 `System.Random(int seed)` 와 같다. `int.MinValue` 는 원본의
/// 특수 처리(`Math.Abs` 오버플로 회피)를 그대로 따른다.
#[derive(Debug, Clone)]
pub struct DotNetRandom {
    seed_array: [i32; 56],
    inext: usize,
    inextp: usize,
}

/// `System.Random` 의 `int.MaxValue` (MBIG).
const MBIG: i32 = i32::MAX;
/// 초기화 기준값 (MSEED).
const MSEED: i32 = 161_803_398;

impl DotNetRandom {
    /// `new Random(seed)` 와 같은 상태를 만든다.
    pub fn new(seed: i32) -> Self {
        let subtraction = if seed == i32::MIN {
            i32::MAX
        } else {
            seed.abs()
        };
        let mut seed_array = [0i32; 56];
        let mut mj = MSEED - subtraction;
        seed_array[55] = mj;
        let mut mk = 1i32;
        for i in 1..55 {
            let ii = (21 * i) % 55;
            seed_array[ii] = mk;
            // C# unchecked 산술과 같게 감싼다(`int.MinValue` 시드에서 필요).
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(MBIG);
            }
            mj = seed_array[ii];
        }
        for _k in 1..5 {
            for i in 1..56 {
                seed_array[i] = seed_array[i].wrapping_sub(seed_array[1 + (i + 30) % 55]);
                if seed_array[i] < 0 {
                    seed_array[i] = seed_array[i].wrapping_add(MBIG);
                }
            }
        }
        Self {
            seed_array,
            inext: 0,
            inextp: 21,
        }
    }

    /// `InternalSample()`.
    fn internal_sample(&mut self) -> i32 {
        let mut loc_inext = self.inext + 1;
        if loc_inext >= 56 {
            loc_inext = 1;
        }
        let mut loc_inextp = self.inextp + 1;
        if loc_inextp >= 56 {
            loc_inextp = 1;
        }
        let mut ret = self.seed_array[loc_inext] - self.seed_array[loc_inextp];
        if ret == MBIG {
            ret -= 1;
        }
        if ret < 0 {
            ret += MBIG;
        }
        self.seed_array[loc_inext] = ret;
        self.inext = loc_inext;
        self.inextp = loc_inextp;
        ret
    }

    /// `NextDouble()` (= `Sample()`). `[0, 1)` 구간.
    pub fn next_double(&mut self) -> f64 {
        f64::from(self.internal_sample()) * (1.0 / f64::from(MBIG))
    }

    /// `Next(maxValue)`. `maxValue < 0` 은 원본과 같이 패닉.
    pub fn next(&mut self, max_value: i32) -> i32 {
        assert!(max_value >= 0, "maxValue must be non-negative");
        (self.next_double() * f64::from(max_value)) as i32
    }

    /// `Next(minValue, maxValue)`.
    pub fn next_range(&mut self, min_value: i32, max_value: i32) -> i32 {
        assert!(min_value <= max_value, "minValue must be <= maxValue");
        let range = i64::from(max_value) - i64::from(min_value);
        if range <= i64::from(i32::MAX) {
            (self.next_double() * range as f64) as i32 + min_value
        } else {
            (((self.sample_for_large_range() * range as f64) as i64) + i64::from(min_value)) as i32
        }
    }

    /// `GetSampleForLargeRange()`. 구간 폭이 `int.MaxValue` 를 넘을 때만 쓴다.
    fn sample_for_large_range(&mut self) -> f64 {
        let mut result = self.internal_sample();
        if self.internal_sample() % 2 == 0 {
            result = -result;
        }
        let mut d = f64::from(result);
        d += f64::from(i32::MAX - 1);
        d /= 2.0 * f64::from(i32::MAX as u32) - 1.0;
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_advances_and_stays_in_range() {
        let mut r = DotNetRandom::new(42);
        let mut first = Vec::new();
        for _ in 0..8 {
            let v = r.next_double();
            assert!((0.0..1.0).contains(&v));
            first.push(v);
        }
        // 같은 시드는 같은 수열을 낸다.
        let mut r2 = DotNetRandom::new(42);
        for v in first {
            assert_eq!(v.to_bits(), r2.next_double().to_bits());
        }
    }

    #[test]
    fn next_range_covers_bounds() {
        let mut r = DotNetRandom::new(7);
        for _ in 0..1000 {
            let v = r.next_range(-5, 6);
            assert!((-5..=5).contains(&v));
        }
        for _ in 0..100 {
            assert_eq!(r.next_range(3, 4), 3);
        }
    }

    #[test]
    fn int_min_seed_is_supported() {
        let mut r = DotNetRandom::new(i32::MIN);
        let a = r.next_double();
        assert!((0.0..1.0).contains(&a));
    }
}
