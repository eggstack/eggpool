# Upgrade, rollback, and installation ownership

EggPool's current package is a native Rust executable distributed as a
platform-specific wheel. The package channel is PyPI; the supported wheel
targets are Linux x86_64, Linux aarch64, and macOS arm64. Windows and other
unqualified targets have no Rust wheel and are unsupported.

The wheel keeps `Requires-Python >=3.11` because package managers need a
compatible environment when an operator explicitly selects a supported
historical Python-era release. The running EggPool process does not import or
execute the package-management interpreter.

## Fresh installs

The public one-shot installer is binary-first for current-native releases.
It resolves the matching versioned `eggpool-<version>-<os>-<arch>` GitHub raw
asset from the stable `SHA256SUMS` sidecar, verifies SHA-256 before execution,
performs a staged self-check, and commits it atomically to
`~/.local/bin/eggpool` as `standalone-rust`. It never invokes uv, pipx, pip,
Python, Cargo, or a source build:

```bash
bash -o pipefail -c 'curl -fsSL https://raw.githubusercontent.com/eggstack/eggpool/main/scripts/install.sh | bash' && export PATH="$HOME/.local/bin:$PATH"
```

Explicit package-manager alternatives remain supported (they require
Python `>=3.11` for package management, unlike the raw-binary default):

```bash
uv tool install eggpool
pipx install eggpool
cargo install eggpool
```

The installer preserves an existing `~/.config/eggpool/config.toml`, database,
and `.env`. It never clones the repository for a normal install. Existing
installations retain their owner: native installs delegate to
`eggpool update`, legacy Python-era installs use their owning manager, and
source-checkout or ambiguous ownership fails closed. Check the
selected authority and current version with:

```bash
eggpool install-provenance
eggpool version
eggpool runtime-status
```

## Existing Python-era installs

No config or database relocation is needed. Run the ordinary update or the
public installer upgrade path:

```bash
eggpool update
eggpool check-config
eggpool runtime-status
```

The owning package manager replaces the Python wheel with the Rust wheel and
the service is restarted after the new executable passes its self-check. The
systemd unit keeps its manager-exposed executable path; it does not source a
user shell startup file as root.

## Exact upgrades and rollback

`eggpool update VERSION` accepts `VERSION` or `vVERSION` and resolves one exact
catalogued target. The same command intentionally supports exact upgrades and
downgrades:

```bash
eggpool update 0.8.3
eggpool update 0.7.4
```

The Python-era rollback window is limited to the catalogued schema-compatible
versions (currently 0.6.7 through 0.7.4). The owning environment must provide
Python 3.11 or newer for a Python-era target. An unsupported, unavailable, or
DB/config-incompatible target is rejected before mutation. Package-manager
provenance is retained: uv uses uv, pipx uses pipx, and a pip/venv install uses
that environment's Python interpreter.

The update never resets, relocates, or downgrades the database. Config, DB,
and `.env` paths remain in place. If a post-install self-check or service
restart fails, the updater attempts the previous exact target and reports the
manual command when recovery also fails. Follow that emitted command, for
example:

```bash
eggpool update 0.8.3
```

After a successful rollback, return to the current Rust release with either
the latest compatible release or an exact version:

```bash
eggpool update
eggpool update 0.8.3
```

## Operator-public instances

An instance running the `public-paid` deployment profile needs one declared
public origin: `[registration].base_url`. The leaf's name is historical — it
was introduced for verification links — and it is now the origin every public
page, the sitemap, and the canonical link are built from. A `public-paid`
instance that never set it refuses to start after the upgrade, naming
`[registration].base_url` in the refusal. Set the leaf, then restart the
service: the prerequisite is evaluated at config load and again when a
generation is published, so it is a restart-required change and a reload cannot
introduce it.

A `public-invited` instance already declares the leaf. A `local` instance is
unaffected, and an instance whose listener is not loopback without a declared
proxy keeps running with a startup warning rather than being refused.

## Container images

The OCI container channel for Linux x86_64 (`linux/amd64`) and Linux aarch64
(`linux/arm64`) runs the same native executable from a digest-pinned minimal
base as fixed non-root user `65532:65532`, with no shell and no baked
configuration, database, or secrets. Images are published only under exact
version tags on `ghcr.io/eggstack/eggpool`; there is no moving `latest`, minor,
or major tag. The `eggpool update` and package-manager ownership paths above
describe wheel and standalone installs and do not manage a container image;
the container is updated by the container runtime.

Upgrade by changing the image reference to the exact next version tag (or an
immutable `@sha256` digest) and recreating the service with the same read-only
configuration mount and persistent `/var/lib/eggpool` data volume:

```bash
EGGPOOL_IMAGE=ghcr.io/eggstack/eggpool:<next-version> docker compose up -d
```

Exact-tag rollback uses the same operation with the previous exact tag or
digest and keeps the data volume in place. The update never resets, relocates,
or downgrades the database or `.env`. The container runs foreground
`serve --verbose`; SIGTERM follows the existing graceful shutdown path, and
`docker stop`/recreation is the normal restart. Because configuration is
mounted read-only, there is no in-container configuration mutation or
signal-based reload shim: edit the mounted file on the host and recreate the
container. The same `eggpool install-provenance` and version checks report the
executable inside the image, but image ownership belongs to the operator's
container runtime.

TLS termination, reverse proxy, PostgreSQL or another external database,
multi-instance coordination, backups, and secret replication remain
operator-owned and are not supplied by the image or Compose reference. The
image digest proves byte integrity only and is not a signature or
trusted-provenance claim (`security-hardening` M006 remains separate). Never
replace the exact tag with `latest` or a floating tag; see
[Container deployment](deployment.md#container-deployment-oci-images) for the
configuration, volume, probe, and bootstrap contract.

## Install-aware update authority

| Installation | `eggpool update` authority |
|---|---|
| uv-managed wheel | the owning uv tool environment |
| pipx-managed wheel | the owning pipx environment |
| pip/venv wheel | that environment's Python interpreter and pip |
| standalone Rust binary | verified GitHub raw release asset |
| source checkout | explicit developer source workflow |
| ambiguous ownership | fail closed with recovery guidance |

The command refuses to guess when the executable and package metadata do not
identify one owner. Do not delete the database to resolve an ownership or
rollback error; install through the intended owner or use the manual command
printed by the updater.

## Standalone Rust binaries

Standalone Rust installs are distinct from package-managed PyPI installs. Their
latest/exact Rust update uses the verified raw executable and SHA-256 digest
from the GitHub release authority. They cannot downgrade directly to a
Python-era package. Ordinary standalone updates remain standalone via native
`eggpool update` and no longer require `--adopt-standalone`.

To explicitly migrate a standalone install into wheel management, use:

```bash
bash -o pipefail -c 'curl -fsSL https://raw.githubusercontent.com/eggstack/eggpool/main/scripts/install.sh | bash -- --adopt-standalone' && export PATH="$HOME/.local/bin:$PATH"
```

Adoption is an advanced compatibility operation: it preserves a rollback copy
and restores it if package installation or self-check fails. Without the flag,
an existing standalone install is updated in place and stays standalone.

## Source checkouts and unsupported targets

A source checkout is a developer/reference workflow, not a normal install.
Build and run the current Rust application with explicit Cargo paths:

```bash
cargo build --manifest-path rust/Cargo.toml
rust/target/debug/eggpool --help
rust/target/debug/eggpool --config ./config.toml check-config
```

Use the checkout's `packaging/pypi/pyproject.toml` only when building a local
Rust wheel for qualification. The repository root `pyproject.toml` contains
tooling configuration only; it is not an EggPool package and is never a
runtime fallback. Historical Python source is recoverable from the immutable
reference commit recorded in [migration history](migration-history.md), not
from a current source package.

The Rust wheel's `Requires-Python >=3.11` is a package-manager compatibility
floor for explicit historical transitions, not a runtime interpreter
dependency. On Windows or another unsupported target, installation fails
before any existing installation is changed; no source-build fallback exists.

On Windows or another unsupported target, no Rust wheel is selected and no
source-build fallback is allowed. Existing installations are not mutated by a
failed compatibility precheck.
