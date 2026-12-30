#!/usr/bin/env python3
"""Stage the minimal OCI build context from the validated release bundle.

The container image must package the exact raw executable that the release
workflow already built and validated. This script reads the aggregate release
manifest, finds the raw artifact for the requested target class, verifies the
file's SHA-256 digest against the manifest, and copies the bytes verbatim into
a fresh build context. It never compiles, rewrites, or downloads anything.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import sys
from pathlib import Path
from typing import Any, cast

TARGET_CLASSES = {
    "linux-x86_64": "linux/amd64",
    "linux-aarch64": "linux/arm64",
}
_SHA256_LENGTH = 64


class ContainerContextError(ValueError):
    """A release bundle could not be staged for container packaging."""


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    try:
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
    except OSError as error:
        raise ContainerContextError("raw release artifact could not be read") from error
    return digest.hexdigest()


def manifest_raw_artifact(
    manifest: dict[str, Any], *, version: str, target_class: str
) -> tuple[str, str]:
    """Return the validated raw filename and SHA-256 for one target class."""
    if manifest.get("release_version") != version:
        raise ContainerContextError(
            "release manifest version disagrees with the requested version"
        )
    artifacts = manifest.get("artifacts")
    if not isinstance(artifacts, list):
        raise ContainerContextError("release manifest has no artifact list")
    for raw_item in cast("list[object]", artifacts):
        if not isinstance(raw_item, dict):
            continue
        item = cast("dict[str, Any]", raw_item)
        if item.get("product_target") != target_class:
            continue
        if item.get("kind") != "eggpool":
            continue
        raw = item.get("raw")
        if not isinstance(raw, dict):
            raise ContainerContextError(
                f"release manifest raw entry is missing for {target_class}"
            )
        raw_entry = cast("dict[str, Any]", raw)
        filename = raw_entry.get("filename")
        digest = raw_entry.get("sha256")
        if not isinstance(filename, str) or not filename:
            raise ContainerContextError("raw release filename is missing")
        if not isinstance(digest, str) or len(digest) != _SHA256_LENGTH:
            raise ContainerContextError("raw release SHA-256 is invalid")
        try:
            int(digest, 16)
        except ValueError as error:
            raise ContainerContextError("raw release SHA-256 is invalid") from error
        expected_name = f"eggpool-{version}-{target_class}"
        if filename != expected_name:
            raise ContainerContextError(
                "raw release filename disagrees with the requested target"
            )
        return filename, digest.lower()
    raise ContainerContextError(
        f"release manifest has no raw artifact for {target_class}"
    )


def stage_context(
    *,
    manifest_path: Path,
    raw_dir: Path,
    version: str,
    target_class: str,
    output: Path,
) -> dict[str, str]:
    """Verify the raw artifact digest and write a fresh container build context."""
    if target_class not in TARGET_CLASSES:
        raise ContainerContextError(
            f"unsupported container target class: {target_class}"
        )
    if not version or any(character.isspace() for character in version):
        raise ContainerContextError("release version is missing or malformed")
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ContainerContextError("release manifest could not be read") from error
    if not isinstance(manifest, dict):
        raise ContainerContextError("release manifest is not an object")
    filename, expected_digest = manifest_raw_artifact(
        cast("dict[str, Any]", manifest), version=version, target_class=target_class
    )
    raw_artifact = raw_dir / filename
    if not raw_artifact.is_file():
        raise ContainerContextError("raw release artifact is missing from the bundle")
    actual_digest = _sha256(raw_artifact)
    if actual_digest != expected_digest:
        raise ContainerContextError(
            "raw release artifact digest disagrees with the aggregate manifest"
        )
    if output.exists():
        if output.is_symlink() or output.is_file():
            output.unlink()
        else:
            shutil.rmtree(output)
    output.mkdir(parents=True, exist_ok=True)
    staged_executable = output / "eggpool"
    shutil.copyfile(raw_artifact, staged_executable)
    staged_executable.chmod(0o755)
    data_dir = output / "data"
    data_dir.mkdir()
    (data_dir / ".keep").write_bytes(b"")
    return {
        "status": "pass",
        "target_class": target_class,
        "platform": TARGET_CLASSES[target_class],
        "raw_filename": filename,
        "raw_sha256": actual_digest,
        "context": str(output),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--raw-dir", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--target-class", choices=sorted(TARGET_CLASSES), required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        result = stage_context(
            manifest_path=args.manifest,
            raw_dir=args.raw_dir,
            version=args.version,
            target_class=args.target_class,
            output=args.output,
        )
    except (ContainerContextError, OSError) as error:
        print(f"container build context staging failed: {error}", file=sys.stderr)
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
