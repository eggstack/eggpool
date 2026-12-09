# Geography asset provenance

The bundled country asset is `ip_country.deflate`. It is the only
address-to-country table the instance owns, and it is the one ADR-0032
decision 6 names.

## Source

- Upstream project: the `geo-whois-asn-country` database published by the
  `ip-location-db` project, preprocessed into a TSV range table by
  `tdulcet/ip-geolocation-dbs`.
- Retrieved from
  `https://gitlab.com/tdulcet/ip-geolocation-dbs/-/raw/main/geo-whois-asn-country/ipv4.tsv`
  and the matching `ipv6.tsv`.
- Content: IPv4 and IPv6 network ranges with their ISO 3166-1 alpha-2
  country code, merged from the five Regional Internet Registries'
  IP-ASN, WHOIS and OpenGeoFeed databases.

## Licence

The upstream database is released into the public domain under **CC0 1.0
Universal**. Redistribution is unrestricted, no attribution is required,
and no share-alike obligation attaches to this repository. The
preprocessing in `tdulcet/ip-geolocation-dbs` carries the same terms.

## Format

The asset is raw DEFLATE (RFC 1951), with no zlib or gzip wrapper, so it
is inflated with `miniz_oxide::deflate::decompress_to_vec`. The
decompressed payload is:

```text
"EGGCTRY1"          8 bytes, magic
country_count       varint (LEB128)
country_count       2-byte ASCII ISO 3166-1 alpha-2 codes, ascending
section_count      varint
per section:
  address_bits     varint (32 for IPv4, 128 for IPv6)
  row_count        varint
  row_count rows of:
    start_delta     varint, the distance from the previous row's start
                    address (the first row's distance is from zero)
    length          varint, the inclusive count of addresses in the range
    country_index   varint, an index into the country table
```

Sections appear in ascending address-bit order, and every section's rows
are sorted by start address. A lookup binary-searches the section for the
address family and then binary-searches the rows.

## Regeneration

The build does not fetch this asset. To refresh it, re-download both
upstream TSV files, rebuild the payload in the order above, re-encode it
as raw DEFLATE, and record the new `sha256` in
`rust/assets/runtime-manifest.json`.
