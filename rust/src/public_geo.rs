//! Bundled, country-granularity IP address lookup.
//!
//! The embedded raw-DEFLATE index is decoded on the first lookup only. A
//! malformed asset is treated as an empty index so request admission remains
//! available even if the optional geography data cannot be read.

use std::{cmp::Ordering, net::IpAddr, sync::OnceLock};

const MAGIC: &[u8; 8] = b"EGGCTRY1";
const ASSET: &[u8] = include_bytes!("../assets/geo/ip_country.deflate");

static INDEX: OnceLock<CountryIndex> = OnceLock::new();

#[derive(Default)]
struct CountryIndex {
    countries: Vec<&'static str>,
    ipv4: Vec<CountryRange>,
    ipv6: Vec<CountryRange>,
}

#[derive(Clone, Copy)]
struct CountryRange {
    start: u128,
    end: u128,
    country_index: usize,
}

impl CountryIndex {
    fn parse(payload: &[u8]) -> Option<Self> {
        if payload.get(..MAGIC.len())? != MAGIC {
            return None;
        }
        let mut cursor = MAGIC.len();
        let country_count = read_count(payload, &mut cursor, 2)?;
        let mut owned_countries = Vec::new();
        owned_countries.try_reserve(country_count).ok()?;
        for _ in 0..country_count {
            let end = cursor.checked_add(2)?;
            let code_bytes = payload.get(cursor..end)?;
            cursor = end;
            if !code_bytes.iter().all(u8::is_ascii_uppercase) {
                return None;
            }
            let code = std::str::from_utf8(code_bytes).ok()?;
            if owned_countries
                .last()
                .is_some_and(|previous: &String| previous.as_str() >= code)
            {
                return None;
            }
            owned_countries.push(code.to_owned());
        }

        let section_count = read_count(payload, &mut cursor, 1)?;
        if section_count > 2 {
            return None;
        }
        let mut index = Self::default();
        let mut previous_bits = 0_u128;
        for _ in 0..section_count {
            let address_bits = read_varint(payload, &mut cursor)?;
            if !matches!(address_bits, 32 | 128) || address_bits <= previous_bits {
                return None;
            }
            previous_bits = address_bits;
            let row_count = read_count(payload, &mut cursor, 3)?;
            let ranges = if address_bits == 32 {
                &mut index.ipv4
            } else {
                &mut index.ipv6
            };
            ranges.try_reserve(row_count).ok()?;
            let max_address = if address_bits == 32 {
                u32::MAX as u128
            } else {
                u128::MAX
            };
            let mut previous_start = 0_u128;
            let mut previous_end = None;
            for _ in 0..row_count {
                let start = previous_start.checked_add(read_varint(payload, &mut cursor)?)?;
                let length = read_varint(payload, &mut cursor)?;
                let country_index = usize::try_from(read_varint(payload, &mut cursor)?).ok()?;
                if length == 0 || start > max_address || country_index >= country_count {
                    return None;
                }
                let end = start.checked_add(length.checked_sub(1)?)?;
                if end > max_address || previous_end.is_some_and(|end| start <= end) {
                    return None;
                }
                ranges.push(CountryRange {
                    start,
                    end,
                    country_index,
                });
                previous_start = start;
                previous_end = Some(end);
            }
        }
        if cursor != payload.len() {
            return None;
        }

        index.countries = owned_countries
            .into_iter()
            .map(|code| -> &'static str { Box::leak(code.into_boxed_str()) })
            .collect();
        Some(index)
    }

    fn country_for(&self, address: IpAddr) -> Option<&'static str> {
        let (ranges, value) = match canonical_ip(address) {
            IpAddr::V4(address) => (&self.ipv4, u32::from(address) as u128),
            IpAddr::V6(address) => (&self.ipv6, u128::from(address)),
        };
        let range = ranges
            .binary_search_by(|range| {
                if value < range.start {
                    Ordering::Greater
                } else if value > range.end {
                    Ordering::Less
                } else {
                    Ordering::Equal
                }
            })
            .ok()
            .and_then(|position| ranges.get(position))?;
        self.countries.get(range.country_index).copied()
    }
}

/// Canonicalize an IPv4-mapped IPv6 address to its IPv4 form.
///
/// A mapped address names the same peer and belongs in the IPv4 tables, not
/// the IPv6 table, which carries no `::ffff:` ranges.
pub(crate) fn canonical_ip(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(address) => address
            .to_ipv4_mapped()
            .map_or(IpAddr::V6(address), IpAddr::V4),
        IpAddr::V4(address) => IpAddr::V4(address),
    }
}

/// Resolve an IP address to the bundled ISO 3166-1 alpha-2 country code.
///
/// Unknown and unassigned ranges return None. The first call performs the
/// one-time asset decode; subsequent lookups only binary-search the in-memory
/// address ranges and allocate nothing.
pub fn country_for(address: IpAddr) -> Option<&'static str> {
    INDEX
        .get_or_init(|| decode_or_empty(ASSET))
        .country_for(address)
}

fn decode_or_empty(asset: &[u8]) -> CountryIndex {
    miniz_oxide::inflate::decompress_to_vec(asset)
        .ok()
        .and_then(|payload| CountryIndex::parse(&payload))
        .unwrap_or_default()
}

fn read_count(input: &[u8], cursor: &mut usize, min_bytes_per_item: usize) -> Option<usize> {
    let count = usize::try_from(read_varint(input, cursor)?).ok()?;
    let remaining = input.len().checked_sub(*cursor)?;
    if count > remaining / min_bytes_per_item {
        return None;
    }
    Some(count)
}

fn read_varint(input: &[u8], cursor: &mut usize) -> Option<u128> {
    let mut value = 0_u128;
    let mut shift = 0_u32;
    for _ in 0..19 {
        let byte = *input.get(*cursor)?;
        *cursor = (*cursor).checked_add(1)?;
        let payload = u128::from(byte & 0x7f);
        if payload > (u128::MAX >> shift) {
            return None;
        }
        value |= payload << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
    }
    None
}

#[cfg(test)]
fn put_varint(output: &mut Vec<u8>, mut value: u128) {
    while value >= 0x80 {
        output.push((value as u8) | 0x80);
        value >>= 7;
    }
    output.push(value as u8);
}

#[cfg(test)]
mod tests {
    use super::{ASSET, CountryIndex, decode_or_empty, put_varint};
    use std::net::Ipv6Addr;

    #[test]
    fn known_ipv4_address_resolves_to_its_country() {
        assert_eq!(super::country_for("8.8.8.8".parse().unwrap()), Some("US"));
    }

    #[test]
    fn an_address_in_an_unassigned_gap_resolves_to_none() {
        assert_eq!(super::country_for("192.0.2.1".parse().unwrap()), None);
    }

    #[test]
    fn known_ipv6_address_resolves_to_its_country() {
        assert_eq!(
            super::country_for("2001:4860:4860::8888".parse().unwrap()),
            Some("US")
        );
    }

    #[test]
    fn an_ipv4_mapped_address_uses_the_ipv4_table() {
        assert_eq!(
            super::country_for("::ffff:8.8.8.8".parse().unwrap()),
            Some("US")
        );
        assert_eq!(
            super::canonical_ip("::ffff:8.8.8.8".parse().unwrap()),
            "8.8.8.8".parse::<std::net::IpAddr>().unwrap()
        );
        assert_eq!(
            super::canonical_ip("2001:4860:4860::8888".parse().unwrap()),
            "2001:4860:4860::8888".parse::<std::net::IpAddr>().unwrap()
        );
    }

    #[test]
    fn parser_reads_the_documented_delta_range_layout() {
        let mut payload = b"EGGCTRY1".to_vec();
        put_varint(&mut payload, 2);
        payload.extend_from_slice(b"AUUS");
        put_varint(&mut payload, 2);

        put_varint(&mut payload, 32);
        put_varint(&mut payload, 2);
        put_varint(&mut payload, 0x0a00_0000);
        put_varint(&mut payload, 256);
        put_varint(&mut payload, 0);
        // Delta is from the previous start, leaving 10.0.1.0/24 as a gap.
        put_varint(&mut payload, 512);
        put_varint(&mut payload, 256);
        put_varint(&mut payload, 1);

        put_varint(&mut payload, 128);
        put_varint(&mut payload, 1);
        put_varint(
            &mut payload,
            u128::from("2001:db8::".parse::<Ipv6Addr>().unwrap()),
        );
        put_varint(&mut payload, 256);
        put_varint(&mut payload, 0);

        let index = CountryIndex::parse(&payload).expect("documented payload parses");
        assert_eq!(index.country_for("10.0.0.42".parse().unwrap()), Some("AU"));
        assert_eq!(index.country_for("10.0.2.42".parse().unwrap()), Some("US"));
        assert_eq!(index.country_for("10.0.1.42".parse().unwrap()), None);
        assert_eq!(
            index.country_for("2001:db8::42".parse().unwrap()),
            Some("AU")
        );
    }

    #[test]
    fn truncated_asset_is_rejected_without_panicking() {
        let truncated = &ASSET[..ASSET.len() / 2];
        let index = decode_or_empty(truncated);
        assert!(index.ipv4.is_empty());
        assert!(index.ipv6.is_empty());
        assert_eq!(index.country_for("8.8.8.8".parse().unwrap()), None);
    }
}
