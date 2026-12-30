#!/usr/bin/env python3
"""Publish the exact verified EggPool container images under one version tag.

The two architecture archives are loaded from immutable release-workflow
artifacts, checked against the aggregate release manifest and their
qualification results, pushed only under exact architecture-qualified tags,
and combined into a multi-architecture OCI index published at the exact
version tag. No moving tag is ever created, and an existing exact or
architecture-qualified tag makes publication fail closed before any push.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any, Protocol, cast

VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+$")
DIGEST_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
IMAGE_ID_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
EXPECTED_PLATFORMS: dict[str, str] = {
    "linux/amd64": "amd64",
    "linux/arm64": "arm64",
}
PLATFORM_TARGET_CLASSES: dict[str, str] = {
    "linux/amd64": "linux-x86_64",
    "linux/arm64": "linux-aarch64",
}
QUALIFICATION_FILE = "qualification.json"
IMAGE_ARCHIVE_FILE = "image.tar"
VERSION_LABEL = "org.opencontainers.image.version"
REVISION_LABEL = "org.opencontainers.image.revision"


class PublicationError(ValueError):
    """The verified container images cannot be published safely."""


class ContainerPublisher(Protocol):
    """The registry and local-image operations publication needs."""

    def load_archive(self, archive: Path) -> None: ...

    def inspect_image(self, reference: str) -> Mapping[str, Any]: ...

    def manifest_exists(self, reference: str) -> bool: ...

    def push_image(self, local_reference: str, remote_reference: str) -> None: ...

    def remote_digest(self, reference: str) -> str: ...

    def create_index(self, reference: str, members: Sequence[str]) -> None: ...

    def inspect_index(self, reference: str) -> tuple[str, set[str]]: ...


def image_references(registry: str, repository: str, version: str) -> dict[str, object]:
    """Return the exact version tag and exact architecture-qualified tags."""
    if not VERSION_RE.fullmatch(version):
        raise PublicationError("container release version is malformed")
    if not registry or "/" in registry or ":" in registry:
        raise PublicationError("container registry is malformed")
    if not repository or repository.startswith("/") or repository.endswith("/"):
        raise PublicationError("container repository is malformed")
    base = f"{registry}/{repository}"
    return {
        "base": base,
        "version": f"{base}:{version}",
        "platforms": {
            platform: f"{base}:{version}-{platform.replace('/', '-')}"
            for platform in EXPECTED_PLATFORMS
        },
    }


def local_image_reference(version: str, platform: str) -> str:
    """Return the local tag built by the architecture release job."""
    if not VERSION_RE.fullmatch(version):
        raise PublicationError("container release version is malformed")
    if platform not in EXPECTED_PLATFORMS:
        raise PublicationError("container platform is not supported")
    return f"eggpool-ci:{version}-{platform.replace('/', '-')}"


def _load_json(path: Path, what: str) -> dict[str, Any]:
    try:
        parsed: object = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise PublicationError(f"{what} could not be read") from error
    if not isinstance(parsed, dict):
        raise PublicationError(f"{what} is not a JSON object")
    return cast("dict[str, Any]", parsed)


def load_manifest(path: Path, *, version: str) -> dict[str, Any]:
    manifest = _load_json(path, "release manifest")
    if manifest.get("release_version") != version:
        raise PublicationError("release manifest version disagrees with publication")
    commit = manifest.get("source_commit")
    if not isinstance(commit, str) or not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise PublicationError("release manifest source commit is malformed")
    artifacts = manifest.get("artifacts")
    if not isinstance(artifacts, list):
        raise PublicationError("release manifest has no artifact list")
    return manifest


def _manifest_artifact(
    manifest: Mapping[str, Any], *, version: str, target_class: str
) -> Mapping[str, Any]:
    artifacts = manifest.get("artifacts")
    if not isinstance(artifacts, list):
        raise PublicationError("release manifest has no artifact list")
    matches: list[dict[str, Any]] = []
    for item in cast("list[object]", artifacts):
        if not isinstance(item, dict):
            continue
        mapping = cast("dict[str, Any]", item)
        if (
            mapping.get("kind") == "eggpool"
            and mapping.get("product_target") == target_class
        ):
            matches.append(mapping)
    if len(matches) != 1:
        raise PublicationError(
            f"release manifest must contain one artifact for {target_class}"
        )
    artifact = matches[0]
    raw = artifact.get("raw")
    if not isinstance(raw, Mapping):
        raise PublicationError(
            f"release manifest raw artifact is missing: {target_class}"
        )
    raw_map = cast("Mapping[str, Any]", raw)
    expected_name = f"eggpool-{version}-{target_class}"
    if raw_map.get("filename") != expected_name:
        raise PublicationError(
            f"release manifest raw artifact filename disagrees: {target_class}"
        )
    digest = raw_map.get("sha256")
    if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
        raise PublicationError(
            f"release manifest raw artifact digest is malformed: {target_class}"
        )
    qualification = artifact.get("qualification")
    if not isinstance(qualification, Mapping):
        raise PublicationError(
            f"release manifest qualification did not pass: {target_class}"
        )
    if cast("Mapping[str, Any]", qualification).get("result") != "pass":
        raise PublicationError(
            f"release manifest qualification did not pass: {target_class}"
        )
    return raw_map


def load_qualification(
    path: Path, *, version: str, platform: str, manifest: Mapping[str, Any]
) -> dict[str, Any]:
    """Load and verify one architecture's container qualification result."""
    if platform not in EXPECTED_PLATFORMS:
        raise PublicationError("container platform is not supported")
    result = _load_json(path, "container qualification result")
    target_class = PLATFORM_TARGET_CLASSES[platform]
    raw = _manifest_artifact(manifest, version=version, target_class=target_class)
    if result.get("status") != "pass":
        raise PublicationError(f"container qualification did not pass: {platform}")
    if result.get("version") != version:
        raise PublicationError(f"container qualification version disagrees: {platform}")
    if result.get("platform") != platform:
        raise PublicationError(
            f"container qualification platform disagrees: {platform}"
        )
    if result.get("raw_sha256") != raw.get("sha256"):
        raise PublicationError(
            f"container qualification raw digest disagrees: {platform}"
        )
    if result.get("executable_sha256") != raw.get("sha256"):
        raise PublicationError(
            f"container qualification executable digest disagrees: {platform}"
        )
    if result.get("revision") != manifest.get("source_commit"):
        raise PublicationError(
            f"container qualification revision disagrees: {platform}"
        )
    image_id = result.get("image_id")
    if not isinstance(image_id, str) or not IMAGE_ID_RE.fullmatch(image_id):
        raise PublicationError(
            f"container qualification image identity is malformed: {platform}"
        )
    checks = result.get("checks")
    if not isinstance(checks, Mapping) or not checks:
        raise PublicationError(
            f"container qualification checks are missing: {platform}"
        )
    if any(value != "pass" for value in cast("Mapping[str, Any]", checks).values()):
        raise PublicationError(
            f"container qualification checks did not pass: {platform}"
        )
    if str(result.get("uid")) != "65532" or str(result.get("gid")) != "65532":
        raise PublicationError(
            f"container qualification user is not the fixed identity: {platform}"
        )
    return result


def _labels(inspection: Mapping[str, Any]) -> Mapping[str, Any]:
    config = inspection.get("Config")
    if not isinstance(config, Mapping):
        raise PublicationError("loaded container image config is missing")
    labels = cast("Mapping[str, Any]", config).get("Labels")
    if not isinstance(labels, Mapping):
        raise PublicationError("loaded container image labels are missing")
    return cast("Mapping[str, Any]", labels)


def _verify_loaded_image(
    inspection: Mapping[str, Any],
    *,
    platform: str,
    qualification: Mapping[str, Any],
    version: str,
    source_commit: str,
) -> None:
    if inspection.get("Id") != qualification.get("image_id"):
        raise PublicationError(f"loaded container image identity disagrees: {platform}")
    if inspection.get("Os") != "linux":
        raise PublicationError(f"loaded container image OS is not Linux: {platform}")
    if inspection.get("Architecture") != EXPECTED_PLATFORMS[platform]:
        raise PublicationError(
            f"loaded container image architecture disagrees: {platform}"
        )
    labels = _labels(inspection)
    if labels.get(VERSION_LABEL) != version:
        raise PublicationError(
            f"loaded container image version label disagrees: {platform}"
        )
    if labels.get(REVISION_LABEL) != source_commit:
        raise PublicationError(
            f"loaded container image revision label disagrees: {platform}"
        )
    config = cast("Mapping[str, Any]", inspection.get("Config"))
    if config.get("Entrypoint") != ["/usr/local/bin/eggpool"]:
        raise PublicationError(
            f"loaded container image entrypoint disagrees: {platform}"
        )
    if config.get("Cmd") != ["serve", "--verbose"]:
        raise PublicationError(
            f"loaded container image default command disagrees: {platform}"
        )
    user = config.get("User")
    if user not in ("65532:65532", "65532"):
        raise PublicationError(
            f"loaded container image user is not the fixed non-root identity: "
            f"{platform}"
        )


def validate_index_inspection(digest: str, platforms: set[str]) -> None:
    """Validate that the published index digest names exactly two platforms."""
    if not DIGEST_RE.fullmatch(digest):
        raise PublicationError("published container index digest is malformed")
    if platforms != set(EXPECTED_PLATFORMS):
        raise PublicationError(
            "published container index platforms disagree with the supported set"
        )


def publish_images(
    publisher: ContainerPublisher,
    *,
    version: str,
    manifest_path: Path,
    archive_directories: Mapping[str, Path],
    registry: str,
    repository: str,
) -> dict[str, object]:
    """Verify both architecture images and publish one exact multi-arch tag."""
    if set(archive_directories) != set(EXPECTED_PLATFORMS):
        raise PublicationError(
            "publication requires exactly the two supported container platforms"
        )
    manifest = load_manifest(manifest_path, version=version)
    source_commit = cast("str", manifest["source_commit"])
    references = image_references(registry, repository, version)
    platform_references = cast("dict[str, str]", references["platforms"])
    exact_reference = cast("str", references["version"])

    qualifications: dict[str, dict[str, Any]] = {}
    locks: dict[str, str] = {}
    for platform in EXPECTED_PLATFORMS:
        directory = archive_directories[platform]
        qualification = load_qualification(
            directory / QUALIFICATION_FILE,
            version=version,
            platform=platform,
            manifest=manifest,
        )
        archive = directory / IMAGE_ARCHIVE_FILE
        if not archive.is_file() or archive.stat().st_size <= 0:
            raise PublicationError(f"container image archive is missing: {platform}")
        locks[platform] = local_image_reference(version, platform)
        publisher.load_archive(archive)
        inspected = publisher.inspect_image(locks[platform])
        _verify_loaded_image(
            inspected,
            platform=platform,
            qualification=qualification,
            version=version,
            source_commit=source_commit,
        )
        qualifications[platform] = qualification

    for reference in (exact_reference, *platform_references.values()):
        if publisher.manifest_exists(reference):
            raise PublicationError(
                "container release tag already exists; refusing to overwrite"
            )

    digests: dict[str, str] = {}
    for platform in EXPECTED_PLATFORMS:
        remote = platform_references[platform]
        publisher.push_image(locks[platform], remote)
        digest = publisher.remote_digest(remote)
        if not DIGEST_RE.fullmatch(digest):
            raise PublicationError(
                f"pushed container image digest is malformed: {platform}"
            )
        digests[platform] = digest

    publisher.create_index(
        exact_reference,
        [platform_references[platform] for platform in EXPECTED_PLATFORMS],
    )
    index_digest, platforms = publisher.inspect_index(exact_reference)
    validate_index_inspection(index_digest, platforms)
    return {
        "status": "pass",
        "version": version,
        "source_commit": source_commit,
        "registry": registry,
        "repository": repository,
        "tag": exact_reference,
        "digest": index_digest,
        "platforms": {
            platform: {
                "tag": platform_references[platform],
                "digest": digests[platform],
                "image_id": qualifications[platform]["image_id"],
            }
            for platform in EXPECTED_PLATFORMS
        },
    }


class DockerPublisher:
    """Local Docker CLI driver for exact-tag image publication."""

    def __init__(self, executable: str) -> None:
        self.executable = executable

    def _run(
        self,
        args: Sequence[str],
        *,
        timeout: float,
        input_text: str | None = None,
    ) -> subprocess.CompletedProcess[str]:
        try:
            return subprocess.run(
                [self.executable, *args],
                check=False,
                input=input_text,
                capture_output=True,
                text=True,
                timeout=timeout,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise PublicationError(
                "bounded container publish command failed"
            ) from error

    def load_archive(self, archive: Path) -> None:
        result = self._run(("load", "--input", str(archive)), timeout=300.0)
        if result.returncode != 0:
            raise PublicationError(
                "container image archive could not be loaded into the runtime"
            )

    def inspect_image(self, reference: str) -> Mapping[str, Any]:
        result = self._run(("image", "inspect", reference), timeout=60.0)
        if result.returncode != 0:
            raise PublicationError("loaded container image could not be inspected")
        try:
            parsed: object = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise PublicationError(
                "loaded container image inspection was not JSON"
            ) from error
        if (
            not isinstance(parsed, list)
            or not parsed
            or not isinstance(parsed[0], dict)
        ):
            raise PublicationError("loaded container image inspection was empty")
        return cast("dict[str, Any]", parsed[0])

    def manifest_exists(self, reference: str) -> bool:
        result = self._run(("manifest", "inspect", reference), timeout=60.0)
        if result.returncode == 0:
            return True
        combined = (result.stderr or result.stdout).lower()
        not_found_markers = (
            "no such manifest",
            "manifest unknown",
            "no such image",
            "not found",
        )
        if any(marker in combined for marker in not_found_markers):
            return False
        raise PublicationError(
            "container registry manifest existence could not be verified"
        )

    def push_image(self, local_reference: str, remote_reference: str) -> None:
        tagged = self._run(("tag", local_reference, remote_reference), timeout=60.0)
        if tagged.returncode != 0:
            raise PublicationError(
                "container image could not be tagged for publication"
            )
        pushed = self._run(("push", remote_reference), timeout=600.0)
        if pushed.returncode != 0:
            raise PublicationError("container image push failed")

    def remote_digest(self, reference: str) -> str:
        result = self._run(("image", "inspect", reference), timeout=60.0)
        if result.returncode != 0:
            raise PublicationError("pushed container image could not be inspected")
        try:
            parsed: object = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise PublicationError(
                "pushed container image inspection was not JSON"
            ) from error
        if (
            not isinstance(parsed, list)
            or not parsed
            or not isinstance(parsed[0], dict)
        ):
            raise PublicationError("pushed container image inspection was empty")
        repo_digests = cast("dict[str, Any]", parsed[0]).get("RepoDigests")
        if not isinstance(repo_digests, list):
            raise PublicationError("pushed container image digest is missing")
        prefix = f"{reference}@"
        for entry in cast("list[object]", repo_digests):
            if isinstance(entry, str) and entry.startswith(prefix):
                return entry[len(prefix) :]
        raise PublicationError("pushed container image digest is missing")

    def create_index(self, reference: str, members: Sequence[str]) -> None:
        result = self._run(
            ("buildx", "imagetools", "create", "--tag", reference, *members),
            timeout=600.0,
        )
        if result.returncode != 0:
            raise PublicationError("container image index could not be created")

    def inspect_index(self, reference: str) -> tuple[str, set[str]]:
        result = self._run(
            ("buildx", "imagetools", "inspect", reference), timeout=120.0
        )
        if result.returncode != 0:
            raise PublicationError(
                "published container image index could not be inspected"
            )
        digest_matches = re.findall(
            r"^\s*Digest:\s+(sha256:[0-9a-f]{64})\s*$", result.stdout, re.MULTILINE
        )
        if not digest_matches:
            raise PublicationError("published container image index has no digest")
        platforms = set(
            re.findall(r"^\s*Platform:\s+(linux/\S+)\s*$", result.stdout, re.MULTILINE)
        )
        return digest_matches[0], platforms


def _emit(payload: Mapping[str, object], output: Path | None) -> None:
    encoded = json.dumps(payload, sort_keys=True)
    if output is not None:
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(encoded + "\n", encoding="utf-8")
    print(encoded)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--container-linux-amd64", type=Path, required=True)
    parser.add_argument("--container-linux-arm64", type=Path, required=True)
    parser.add_argument("--registry", required=True)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)
    docker = shutil.which("docker")
    if docker is None:
        print(
            "container publication failed: container runtime unavailable",
            file=sys.stderr,
        )
        return 1
    publisher = DockerPublisher(docker)
    try:
        result = publish_images(
            publisher,
            version=args.version,
            manifest_path=args.manifest,
            archive_directories={
                "linux/amd64": args.container_linux_amd64,
                "linux/arm64": args.container_linux_arm64,
            },
            registry=args.registry,
            repository=args.repository,
        )
        _emit(result, args.output)
    except (OSError, PublicationError) as error:
        print(f"container publication failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
