-- Migration 0083: Add client_country column to requests table
--
-- The public statistics page publishes a country-level geographic
-- breakdown.  The raw address is never stored: the ingress path resolves
-- the peer address to an ISO 3166-1 alpha-2 country code at write time
-- and records only that code.  The column is nullable because a peer
-- address may resolve to no country.
--
-- The address column client_ip from migration 0019 is unchanged and still
-- has no production writer.

ALTER TABLE requests ADD COLUMN client_country TEXT;
