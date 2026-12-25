//! CPU-only benchmark output shared by the drawing tests and export example.
//! Keep raw integer nanoseconds in observation order for a separate audit.
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
struct Distribution {
    first: u128,
    median_twice: u128,
    p95: u128,
    maximum: u128,
}

fn distribution(timings: &[u128]) -> Distribution {
    let n = timings.len();
    assert!(n > 0);
    let mut sorted = timings.to_owned();
    sorted.sort_unstable();
    Distribution {
        first: timings[0],
        median_twice: sorted[(n - 1) / 2] + sorted[n / 2],
        p95: sorted[(95 * n).div_ceil(100) - 1],
        maximum: sorted[n - 1],
    }
}

pub(crate) fn report(label: &str, warmups: usize, timings: &[Duration]) {
    let ns: Vec<_> = timings.iter().map(Duration::as_nanos).collect();
    let stats = distribution(&ns);
    let raw = ns.iter().map(u128::to_string).collect::<Vec<_>>().join(",");
    println!(
        "cpu_only={label} warmups={warmups} runs={} first_ns={} twice_median_ns={} p95_ns={} max_ns={} samples_ns={raw}",
        timings.len(),
        stats.first,
        stats.median_twice,
        stats.p95,
        stats.maximum
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_counts_from_one_and_even_median_preserves_half_units() {
        for (count, expected) in [
            (1, 1),
            (2, 2),
            (19, 19),
            (20, 19),
            (21, 20),
            (40, 38),
            (240, 228),
        ] {
            let values: Vec<u128> = (1..=count).rev().collect();
            assert_eq!(
                distribution(&values),
                Distribution {
                    first: count,
                    median_twice: count + 1,
                    p95: expected,
                    maximum: count
                }
            );
        }
        let tied = distribution(&[42, 10, 14, 10, 10]);
        assert_eq!(tied.median_twice, 20);
        assert_eq!(tied.p95, 42);
    }
}
