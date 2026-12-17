//! The fixed, code-owned first-token latency histogram.
//!
//! ADR-0034 decision 3 gives the aggregate store a bounded, code-owned
//! distribution so the trailing thirty-day window can publish an estimated
//! percentile without a request-log scan. The buckets live here rather than
//! beside either the writer or the reader because both sides must agree on
//! them exactly: a counter written under one bucket table is only readable
//! under the same one.
//!
//! The measure is `first_byte_ms`, the same measure the request-backed
//! day already publishes as an exact p50 and p99.

/// The number of buckets the histogram carries.
pub const LATENCY_BUCKET_COUNT: usize = 11;

/// The inclusive upper bound of every bucket, in milliseconds.
///
/// The last bucket is open-ended: it holds every observation above
/// `10000`. The lower boundaries sit closer together so a fast response is
/// not lost inside a wide bucket.
pub const LATENCY_BUCKET_UPPER_BOUNDS_MS: [u64; LATENCY_BUCKET_COUNT] = [
    0,
    25,
    50,
    100,
    250,
    500,
    1_000,
    2_000,
    5_000,
    10_000,
    u64::MAX,
];

/// The width of the widest finite band, in milliseconds.
///
/// It bounds the error of a published percentile read from a bounded band:
/// the reported figure is that band's upper bound, so the true value lies at
/// or below it and within one band width. A quantile whose observations fall
/// in the open-ended band above the last finite boundary has no such bound:
/// its figure is that band's lower edge, a floor rather than a ceiling, and
/// the page marks it as one.
pub const LATENCY_RESOLUTION_MS: u64 = 5_000;

/// The bucket an observation of `first_byte_ms` belongs to.
///
/// The bucket is the first whose upper bound reaches the observation, so
/// `0` lands in the bucket bounded by `0` and `25` lands in the bucket
/// bounded by `25`.
#[must_use]
pub fn latency_bucket_index(first_byte_ms: u64) -> usize {
    LATENCY_BUCKET_UPPER_BOUNDS_MS
        .iter()
        .position(|upper| first_byte_ms <= *upper)
        .unwrap_or(LATENCY_BUCKET_COUNT - 1)
}

/// The published upper bound of a bucket, in milliseconds.
///
/// The open-ended bucket reports the last finite boundary, because it has no
/// upper bound of its own and a reader needs a number to compare against.
/// That number is the band's lower edge rather than a ceiling, so a quantile
/// in that band is published as a floor.
#[must_use]
pub fn latency_bucket_upper_bound_ms(index: usize) -> u64 {
    let upper = LATENCY_BUCKET_UPPER_BOUNDS_MS[index.min(LATENCY_BUCKET_COUNT - 1)];
    if upper == u64::MAX {
        LATENCY_BUCKET_UPPER_BOUNDS_MS[LATENCY_BUCKET_COUNT - 2]
    } else {
        upper
    }
}

/// True when the bucket is the histogram's open-ended band.
///
/// The open band has no upper bound of its own, so a quantile whose rank
/// falls in it cannot be published as a bounded figure: the published
/// number is the band's lower edge, and the caller must say so.
#[must_use]
pub fn latency_bucket_is_open(index: usize) -> bool {
    LATENCY_BUCKET_UPPER_BOUNDS_MS[index.min(LATENCY_BUCKET_COUNT - 1)] == u64::MAX
}

#[cfg(test)]
mod tests {
    use super::{
        LATENCY_BUCKET_COUNT, LATENCY_BUCKET_UPPER_BOUNDS_MS, LATENCY_RESOLUTION_MS,
        latency_bucket_index, latency_bucket_is_open, latency_bucket_upper_bound_ms,
    };

    #[test]
    fn an_observation_lands_in_the_bucket_that_reaches_it() {
        assert_eq!(latency_bucket_index(0), 0);
        assert_eq!(latency_bucket_index(1), 1);
        assert_eq!(latency_bucket_index(25), 1);
        assert_eq!(latency_bucket_index(26), 2);
        assert_eq!(latency_bucket_index(100), 3);
        assert_eq!(latency_bucket_index(10_000), 9);
        assert_eq!(latency_bucket_index(10_001), 10);
        assert_eq!(latency_bucket_index(u64::MAX), 10);
    }

    #[test]
    fn the_table_is_sorted_and_bounded() {
        assert_eq!(LATENCY_BUCKET_COUNT, 11);
        assert!(
            LATENCY_BUCKET_UPPER_BOUNDS_MS
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
        assert_eq!(*LATENCY_BUCKET_UPPER_BOUNDS_MS.last().unwrap(), u64::MAX);
    }

    #[test]
    fn the_open_ended_bucket_reports_the_last_finite_boundary() {
        assert_eq!(latency_bucket_upper_bound_ms(10), 10_000);
        assert_eq!(latency_bucket_upper_bound_ms(9), 10_000);
        assert_eq!(latency_bucket_upper_bound_ms(1), 25);
    }

    #[test]
    fn the_open_ended_bucket_is_the_only_open_band() {
        assert!(latency_bucket_is_open(10));
        assert!(!latency_bucket_is_open(9));
        assert!(!latency_bucket_is_open(0));
    }

    #[test]
    fn the_resolution_is_the_widest_finite_bucket() {
        let widest = LATENCY_BUCKET_UPPER_BOUNDS_MS
            .windows(2)
            .take(LATENCY_BUCKET_COUNT - 2)
            .map(|pair| pair[1] - pair[0])
            .max()
            .unwrap();
        assert_eq!(widest, LATENCY_RESOLUTION_MS);
    }
}
