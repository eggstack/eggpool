#!/usr/bin/env python3
"""Qualify a built EggPool OCI image in a disposable local container runtime.

The qualifier proves the image is a thin packaging of the exact raw release
executable, runs as the fixed non-root user, starts the existing foreground
server (`serve --verbose`), serves health and readiness on loopback, writes
only under its data volume, stops cleanly on SIGTERM, persists across a
restart, and fails closed on missing or unreadable configuration.

Pure helpers validate an image inspection document and an exported rootfs tar
without a daemon; the Docker CLI driver is isolated behind the runtime
interface so focused tests can exercise every check with a fake runtime.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.request
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Protocol, cast

ROOT = Path(__file__).resolve().parents[1]
SUPPORTED_PLATFORMS = {
    "linux/amd64": "amd64",
    "linux/arm64": "arm64",
}
EXPECTED_UID = 65532
EXPECTED_GID = 65532
EXECUTABLE_PATH = "usr/local/bin/eggpool"
DATA_DIRECTORY_PATH = "var/lib/eggpool"
CONFIG_MOUNT_TARGET = "/etc/eggpool"
CONFIG_FILE_PATH = "/etc/eggpool/config.toml"
DATA_MOUNT_TARGET = "/var/lib/eggpool"
EXPECTED_ENTRYPOINT = ["/usr/local/bin/eggpool"]
EXPECTED_CMD = ["serve", "--verbose"]
PUBLIC_LISTENER_PORT = 11300
SYNTHETIC_BOOTSTRAP_PASSWORD = "release container synthetic bootstrap password 123"
_VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+$")
_IMAGE_ID_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
_SHELL_AND_PACKAGE_PATHS = frozenset(
    {
        "bin/sh",
        "usr/bin/sh",
        "bin/bash",
        "usr/bin/bash",
        "bin/dash",
        "usr/bin/dash",
        "bin/ash",
        "usr/bin/ash",
        "bin/busybox",
        "usr/bin/busybox",
        "bin/toybox",
        "usr/bin/toybox",
        "usr/bin/apt",
        "usr/bin/apt-get",
        "usr/bin/dpkg",
        "usr/bin/rpm",
        "sbin/apk",
        "usr/sbin/apk",
        "usr/bin/curl",
        "usr/bin/wget",
        "bin/curl",
        "bin/wget",
    }
)
_FORBIDDEN_ENV_FRAGMENTS = (
    "API_KEY",
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "CREDENTIAL",
)


class QualificationError(RuntimeError):
    """A bounded, secret-free container qualification failure."""


@dataclass(frozen=True)
class HttpResponse:
    status: int
    content_type: str
    headers: Mapping[str, str]
    body: str


@dataclass(frozen=True)
class EphemeralResult:
    returncode: int
    stdout: str
    stderr: str


class ContainerRuntime(Protocol):
    """The narrow container operations the qualification needs."""

    def inspect_image(self, image: str) -> Mapping[str, Any]: ...

    def export_rootfs(self, image: str, platform: str, output: Path) -> None: ...

    def run_ephemeral(
        self,
        *,
        image: str,
        platform: str,
        user: str,
        mounts: Sequence[str],
        command: Sequence[str] | None,
        input_text: str | None = None,
        timeout: float = 30.0,
    ) -> EphemeralResult: ...

    def start_server(
        self,
        *,
        image: str,
        platform: str,
        user: str,
        mounts: Sequence[str],
        host_port: int,
        name: str,
    ) -> None: ...

    def stop_container(self, name: str, *, timeout: float = 10.0) -> None: ...

    def inspect_container(self, name: str) -> Mapping[str, Any]: ...

    def remove_container(self, name: str) -> None: ...


Probe = Callable[[int, str, float], HttpResponse]


def _mapping(value: object, label: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise QualificationError(f"{label} is missing or malformed")
    return cast("dict[str, Any]", value)


def _string(value: object, label: str) -> str:
    if not isinstance(value, str) or not value:
        raise QualificationError(f"{label} is missing or malformed")
    return value


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    try:
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
    except OSError as error:
        raise QualificationError("file digest could not be computed") from error
    return digest.hexdigest()


def _free_port() -> int:
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return int(listener.getsockname()[1])


def container_mounts(config_dir: Path, data_dir: Path) -> tuple[str, ...]:
    """Return Docker mount arguments: read-only config, writable data."""
    return (
        "--mount",
        (f"type=bind,source={config_dir},target={CONFIG_MOUNT_TARGET},readonly"),
        "--mount",
        f"type=bind,source={data_dir},target={DATA_MOUNT_TARGET}",
    )


def build_container_config(port: int) -> str:
    """Build the local-profile config used only inside the disposable container.

    The declared provider uses a loopback base URL and a disabled models
    endpoint, so startup refresh seeds the static model and persists it without
    issuing any provider HTTP request. That makes `/v1/readyz` genuinely ready
    while the smoke stays fully offline.
    """
    if not 1 <= port <= 65535:
        raise QualificationError("container qualification port is invalid")
    return (
        "# Generated by scripts/qualify_container_image.py in a disposable root.\n"
        "[server]\n"
        'host = "0.0.0.0"\n'
        f"port = {port}\n\n"
        "[database]\n"
        'path = "usage.sqlite3"\n\n'
        "[models]\n"
        "startup_refresh = true\n\n"
        "[providers.provider-a]\n"
        'id = "provider-a"\n'
        'base_url = "http://127.0.0.1:9/v1"\n'
        'protocols = ["openai"]\n\n'
        "[providers.provider-a.auth]\n"
        'mode = "none"\n\n'
        "[providers.provider-a.models_endpoint]\n"
        'method = "DISABLED"\n'
        'path = "/models"\n'
        "required = false\n\n"
        "[[providers.provider-a.accounts]]\n"
        'name = "account-a"\n'
        "enabled = true\n\n"
        "[[providers.provider-a.static_models]]\n"
        'id = "container-smoke-model"\n'
        'protocol = "openai"\n'
        "max_context_tokens = 4096\n"
        "max_input_tokens = 4096\n"
        "max_output_tokens = 64\n"
    )


def validate_image_inspection(
    inspection: Mapping[str, Any],
    *,
    version: str,
    revision: str | None,
    platform: str,
    expected_uid: int = EXPECTED_UID,
    expected_gid: int = EXPECTED_GID,
) -> dict[str, str]:
    """Validate the OCI image config and identity fields."""
    if platform not in SUPPORTED_PLATFORMS:
        raise QualificationError("unsupported container platform")
    if not _VERSION_RE.fullmatch(version):
        raise QualificationError("expected release version is malformed")
    architecture = inspection.get("Architecture")
    if inspection.get("Os") != "linux" or architecture != SUPPORTED_PLATFORMS[platform]:
        raise QualificationError("container image platform disagrees with expectation")
    image_id = _string(inspection.get("Id"), "container image id")
    if _IMAGE_ID_RE.fullmatch(image_id) is None:
        raise QualificationError("container image id is not a pinned digest")
    config = _mapping(inspection.get("Config"), "container image config")

    user = config.get("User")
    if not isinstance(user, str):
        raise QualificationError("container image does not declare a fixed user")
    parts = user.split(":")
    if len(parts) != 2 or not all(part.isdecimal() for part in parts):
        raise QualificationError("container image user must be a numeric UID:GID")
    uid, gid = (int(part) for part in parts)
    if uid != expected_uid or gid != expected_gid or uid == 0 or gid == 0:
        raise QualificationError(
            "container image user is not the fixed non-root identity"
        )

    if config.get("Entrypoint") != EXPECTED_ENTRYPOINT:
        raise QualificationError(
            "container image entrypoint is not the EggPool executable"
        )
    if config.get("Cmd") != EXPECTED_CMD:
        raise QualificationError(
            "container image default command is not serve --verbose"
        )
    if config.get("WorkingDir") != DATA_MOUNT_TARGET:
        raise QualificationError(
            "container image working directory is not the data volume"
        )
    healthcheck = config.get("Healthcheck")
    if isinstance(healthcheck, Mapping):
        mapping = cast("Mapping[str, object]", healthcheck)
        test = mapping.get("Test")
        if test not in (None, ["NONE"]):
            raise QualificationError(
                "container image carries an in-container healthcheck"
            )
    elif healthcheck not in (None, {}):
        raise QualificationError("container image healthcheck is malformed")

    env_entries = config.get("Env")
    if not isinstance(env_entries, list):
        raise QualificationError("container image environment is missing")
    environment: dict[str, str] = {}
    for raw_entry in cast("list[object]", env_entries):
        if not isinstance(raw_entry, str) or "=" not in raw_entry:
            continue
        name, value = raw_entry.split("=", 1)
        environment[name] = value
    if environment.get("EGGPOOL_CONFIG") != CONFIG_FILE_PATH:
        raise QualificationError("container image does not bake the config path")
    if environment.get("HOME") != DATA_MOUNT_TARGET:
        raise QualificationError("container image HOME is not the data volume")
    for key, value in environment.items():
        upper = key.upper()
        if any(fragment in upper for fragment in _FORBIDDEN_ENV_FRAGMENTS):
            raise QualificationError(
                "container image bakes a credential-like environment value"
            )
        if key.startswith("XDG_") and not value.startswith(DATA_MOUNT_TARGET + "/"):
            raise QualificationError("container image XDG path leaves the data volume")

    exposed = config.get("ExposedPorts")
    if not isinstance(exposed, Mapping):
        raise QualificationError("container image declares no exposed listener")
    if f"{PUBLIC_LISTENER_PORT}/tcp" not in cast("Mapping[str, object]", exposed):
        raise QualificationError(
            "container image does not expose the standard listener"
        )

    labels = config.get("Labels")
    if not isinstance(labels, Mapping):
        raise QualificationError("container image OCI labels are missing")
    label_map = cast("Mapping[str, object]", labels)
    for label in (
        "org.opencontainers.image.title",
        "org.opencontainers.image.version",
        "org.opencontainers.image.revision",
        "org.opencontainers.image.licenses",
        "org.opencontainers.image.source",
    ):
        value = label_map.get(label)
        if not isinstance(value, str) or not value or value == "unknown":
            raise QualificationError(f"container image label is missing: {label}")
    if label_map.get("org.opencontainers.image.version") != version:
        raise QualificationError(
            "container image version label disagrees with expectation"
        )
    if (
        revision is not None
        and label_map.get("org.opencontainers.image.revision") != revision
    ):
        raise QualificationError(
            "container image revision label disagrees with expectation"
        )
    return {
        "image_id": image_id,
        "uid": str(uid),
        "gid": str(gid),
        "version_label": str(label_map["org.opencontainers.image.version"]),
        "revision_label": str(label_map["org.opencontainers.image.revision"]),
    }


def _open_rootfs_archive(tar_path: Path) -> tarfile.TarFile:
    try:
        return tarfile.open(name=tar_path, mode="r:*")
    except (OSError, tarfile.TarError) as error:
        raise QualificationError(
            "exported container rootfs could not be read"
        ) from error


def inspect_rootfs_tar(
    tar_path: Path,
    *,
    raw_artifact: Path,
    expected_uid: int = EXPECTED_UID,
    expected_gid: int = EXPECTED_GID,
) -> dict[str, str]:
    """Validate the exported rootfs tar against the exact raw release bytes."""
    if not raw_artifact.is_file():
        raise QualificationError("raw release artifact is missing")
    raw_digest = _sha256_file(raw_artifact)
    with contextlib.closing(_open_rootfs_archive(tar_path)) as archive:
        members: dict[str, tarfile.TarInfo] = {}
        for member in archive.getmembers():
            name = member.name
            while name.startswith("./"):
                name = name[2:]
            name = name.strip("/")
            if not name or name == ".":
                continue
            members[name] = member
            if name in _SHELL_AND_PACKAGE_PATHS:
                raise QualificationError(
                    "container image contains a shell or download/package tool"
                )
            if name == "etc/eggpool" or name.startswith("etc/eggpool/"):
                raise QualificationError(
                    "container image bakes configuration under /etc/eggpool"
                )
            base = name.rsplit("/", 1)[-1]
            if base == ".env" or base.startswith(".env.") or base.endswith(".env"):
                raise QualificationError(
                    "container image contains a baked environment file"
                )
            if base.endswith(
                (".sqlite", ".sqlite3", ".sqlite-wal", ".sqlite-shm", ".db")
            ):
                raise QualificationError(
                    "container image contains a baked database file"
                )
            if (
                name.startswith(DATA_DIRECTORY_PATH + "/")
                and base != ".keep"
                and not members[name].isdir()
            ):
                raise QualificationError(
                    "container image contains baked state under the data volume"
                )
        executable = members.get(EXECUTABLE_PATH)
        if executable is None or not executable.isfile():
            raise QualificationError(
                "container image has no EggPool executable at the fixed path"
            )
        if (executable.mode & 0o777) != 0o755:
            raise QualificationError("container image executable mode is not 0755")
        handle = archive.extractfile(executable)
        if handle is None:
            raise QualificationError("container image executable could not be read")
        digest = hashlib.sha256()
        with handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
        executable_digest = digest.hexdigest()
        if executable_digest != raw_digest:
            raise QualificationError(
                "container image executable digest disagrees with the raw artifact"
            )
        data_directory = members.get(DATA_DIRECTORY_PATH)
        if data_directory is None or not data_directory.isdir():
            raise QualificationError("container image has no writable data directory")
        if data_directory.uid != expected_uid or data_directory.gid != expected_gid:
            raise QualificationError(
                "container image data directory is not owned by the fixed user"
            )
        if data_directory.mode & 0o200 == 0:
            raise QualificationError(
                "container image data directory is not owner-writable"
            )
    return {
        "raw_sha256": raw_digest,
        "executable_sha256": executable_digest,
        "uid": str(expected_uid),
        "gid": str(expected_gid),
        "shell": "absent",
        "package_manager": "absent",
        "baked_config": "absent",
        "baked_database": "absent",
    }


def http_get(port: int, path: str, timeout: float = 1.0) -> HttpResponse:
    """Perform one bounded loopback GET and return status, headers, and body."""
    request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", method="GET")
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            body = response.read(65536).decode("utf-8", "replace")
            headers = {key.lower(): value for key, value in response.headers.items()}
            return HttpResponse(
                status=int(response.status),
                content_type=headers.get("content-type", ""),
                headers=headers,
                body=body,
            )
    except urllib.error.HTTPError as error:
        body = error.read(65536).decode("utf-8", "replace")
        headers = {key.lower(): value for key, value in error.headers.items()}
        return HttpResponse(
            status=int(error.code),
            content_type=headers.get("content-type", ""),
            headers=headers,
            body=body,
        )
    except (urllib.error.URLError, OSError, TimeoutError) as error:
        raise QualificationError("container HTTP probe was unavailable") from error


def wait_for_readiness(probe: Probe, port: int, *, deadline_seconds: float) -> None:
    """Poll health and readiness with one bounded deadline; never a fixed sleep."""
    deadline = time.monotonic() + deadline_seconds
    last_phase = "healthz"
    while True:
        try:
            health = probe(port, "/v1/healthz", 1.0)
            if health.status != 200:
                last_phase = f"healthz status {health.status}"
            else:
                ready = probe(port, "/v1/readyz", 1.0)
                if ready.status == 200:
                    return
                last_phase = f"readyz status {ready.status}"
        except QualificationError:
            last_phase = "connection unavailable"
        if time.monotonic() >= deadline:
            raise QualificationError(
                f"container server did not become ready before deadline ({last_phase})"
            )
        time.sleep(0.1)


def _container_state(inspection: Mapping[str, Any]) -> dict[str, Any]:
    return _mapping(inspection.get("State"), "container state")


def _validate_clean_exit(inspection: Mapping[str, Any]) -> None:
    state = _container_state(inspection)
    if state.get("Status") != "exited":
        raise QualificationError("container did not exit after SIGTERM")
    if state.get("ExitCode") != 0:
        raise QualificationError("container did not exit cleanly on SIGTERM")
    if state.get("OOMKilled") is True:
        raise QualificationError("container was OOM-killed during shutdown")
    if state.get("Pid") not in (0, None):
        raise QualificationError("container left a surviving process after shutdown")


def _assert_data_persisted(data_dir: Path) -> None:
    database = data_dir / "usage.sqlite3"
    if not database.is_file() or database.stat().st_size <= 0:
        raise QualificationError(
            "container did not write its database under the data volume"
        )


def run_qualification(
    runtime: ContainerRuntime,
    probe: Probe,
    *,
    image: str,
    version: str,
    platform: str,
    raw_artifact: Path,
    revision: str | None,
    work_root: Path,
    expected_uid: int = EXPECTED_UID,
    expected_gid: int = EXPECTED_GID,
    ready_deadline: float = 45.0,
    stop_timeout: float = 10.0,
) -> dict[str, Any]:
    """Run every container qualification check against the runtime driver."""
    if platform not in SUPPORTED_PLATFORMS:
        raise QualificationError("unsupported container platform")
    if not _VERSION_RE.fullmatch(version):
        raise QualificationError("expected release version is malformed")
    if not raw_artifact.is_file():
        raise QualificationError("raw release artifact is missing")
    work_root.mkdir(parents=True, exist_ok=True)
    user = f"{expected_uid}:{expected_gid}"

    inspection = runtime.inspect_image(image)
    config_result = validate_image_inspection(
        inspection,
        version=version,
        revision=revision,
        platform=platform,
        expected_uid=expected_uid,
        expected_gid=expected_gid,
    )
    rootfs = work_root / "rootfs.tar"
    runtime.export_rootfs(image, platform, rootfs)
    rootfs_result = inspect_rootfs_tar(
        rootfs,
        raw_artifact=raw_artifact,
        expected_uid=expected_uid,
        expected_gid=expected_gid,
    )

    version_result = runtime.run_ephemeral(
        image=image,
        platform=platform,
        user=user,
        mounts=(),
        command=("version",),
        timeout=30.0,
    )
    if version_result.returncode != 0 or version_result.stdout.strip() != version:
        raise QualificationError(
            "container version command disagrees with the expected release version"
        )

    port = _free_port()
    config_text = build_container_config(port)
    config_dir = work_root / "config"
    config_dir.mkdir(mode=0o755)
    os.chmod(config_dir, 0o755)
    config_file = config_dir / "config.toml"
    config_file.write_text(config_text, encoding="utf-8")
    os.chmod(config_file, 0o644)
    data_dir = work_root / "data"
    data_dir.mkdir(mode=0o777)
    os.chmod(data_dir, 0o777)
    mounts = container_mounts(config_dir, data_dir)

    check_config = runtime.run_ephemeral(
        image=image,
        platform=platform,
        user=user,
        mounts=mounts,
        command=("--config", CONFIG_FILE_PATH, "check-config"),
        timeout=30.0,
    )
    if check_config.returncode != 0:
        raise QualificationError(
            f"container check-config failed with exit code {check_config.returncode}"
        )

    bootstrap = runtime.run_ephemeral(
        image=image,
        platform=platform,
        user=user,
        mounts=mounts,
        command=(
            "--config",
            CONFIG_FILE_PATH,
            "users",
            "bootstrap",
            "release-admin",
            "--password-stdin",
        ),
        input_text=f"{SYNTHETIC_BOOTSTRAP_PASSWORD}\n",
        timeout=30.0,
    )
    if bootstrap.returncode != 0:
        raise QualificationError(
            "container administrator bootstrap failed with exit code "
            f"{bootstrap.returncode}"
        )

    active_containers: list[str] = []
    failure: BaseException | None = None
    try:
        server_name = f"eggpool-qualify-{os.getpid()}-a"
        active_containers.append(server_name)
        runtime.start_server(
            image=image,
            platform=platform,
            user=user,
            mounts=mounts,
            host_port=port,
            name=server_name,
        )
        wait_for_readiness(probe, port, deadline_seconds=ready_deadline)
        if [entry.name for entry in sorted(config_dir.iterdir())] != ["config.toml"]:
            raise QualificationError("container wrote to the read-only config mount")
        if config_file.read_text(encoding="utf-8") != config_text:
            raise QualificationError("container modified the read-only config file")
        _assert_data_persisted(data_dir)

        runtime.stop_container(server_name, timeout=stop_timeout)
        _validate_clean_exit(runtime.inspect_container(server_name))
        runtime.remove_container(server_name)
        active_containers.remove(server_name)

        users = runtime.run_ephemeral(
            image=image,
            platform=platform,
            user=user,
            mounts=mounts,
            command=("--config", CONFIG_FILE_PATH, "users", "list"),
            timeout=30.0,
        )
        if users.returncode != 0 or "release-admin\tadmin" not in users.stdout:
            raise QualificationError(
                "persisted administrator was not observable after container shutdown"
            )

        restart_name = f"eggpool-qualify-{os.getpid()}-b"
        active_containers.append(restart_name)
        runtime.start_server(
            image=image,
            platform=platform,
            user=user,
            mounts=mounts,
            host_port=port,
            name=restart_name,
        )
        wait_for_readiness(probe, port, deadline_seconds=ready_deadline)
        _assert_data_persisted(data_dir)
        runtime.stop_container(restart_name, timeout=stop_timeout)
        _validate_clean_exit(runtime.inspect_container(restart_name))
        runtime.remove_container(restart_name)
        active_containers.remove(restart_name)

        missing_config_dir = work_root / "missing-config"
        missing_config_dir.mkdir(mode=0o755)
        os.chmod(missing_config_dir, 0o755)
        missing_data_dir = work_root / "missing-data"
        missing_data_dir.mkdir(mode=0o777)
        os.chmod(missing_data_dir, 0o777)
        missing = runtime.run_ephemeral(
            image=image,
            platform=platform,
            user=user,
            mounts=container_mounts(missing_config_dir, missing_data_dir),
            command=None,
            timeout=20.0,
        )
        if missing.returncode == 0:
            raise QualificationError("container started without a config file")
        if SYNTHETIC_BOOTSTRAP_PASSWORD in missing.stdout + missing.stderr:
            raise QualificationError("container failure output leaked a credential")

        unreadable_config_dir = work_root / "unreadable-config"
        unreadable_config_dir.mkdir(mode=0o755)
        os.chmod(unreadable_config_dir, 0o755)
        unreadable_file = unreadable_config_dir / "config.toml"
        unreadable_file.write_text(config_text, encoding="utf-8")
        os.chmod(unreadable_file, 0o000)
        unreadable_data_dir = work_root / "unreadable-data"
        unreadable_data_dir.mkdir(mode=0o777)
        os.chmod(unreadable_data_dir, 0o777)
        unreadable = runtime.run_ephemeral(
            image=image,
            platform=platform,
            user=user,
            mounts=container_mounts(unreadable_config_dir, unreadable_data_dir),
            command=("--config", CONFIG_FILE_PATH, "check-config"),
            timeout=20.0,
        )
        if unreadable.returncode == 0:
            raise QualificationError("container accepted an unreadable config file")
        if SYNTHETIC_BOOTSTRAP_PASSWORD in unreadable.stdout + unreadable.stderr:
            raise QualificationError("container failure output leaked a credential")
    except BaseException as error:
        failure = error
        raise
    finally:
        cleanup_error: QualificationError | None = None
        for name in list(active_containers):
            try:
                runtime.remove_container(name)
            except QualificationError as error:
                cleanup_error = cleanup_error or error
            else:
                active_containers.remove(name)
        if cleanup_error is not None and failure is None:
            raise cleanup_error

    return {
        "status": "pass",
        "image": image,
        "image_id": config_result["image_id"],
        "version": version,
        "revision": revision or config_result["revision_label"],
        "platform": platform,
        "raw_sha256": rootfs_result["raw_sha256"],
        "executable_sha256": rootfs_result["executable_sha256"],
        "uid": config_result["uid"],
        "gid": config_result["gid"],
        "checks": {
            "image_config": "pass",
            "non_root_user": "pass",
            "executable_digest": "pass",
            "version_command": "pass",
            "read_only_config": "pass",
            "writable_data": "pass",
            "healthz": "pass",
            "readyz": "pass",
            "sigterm_exit": "pass",
            "persistence_restart": "pass",
            "missing_config": "pass",
            "unreadable_config": "pass",
        },
    }


class DockerCli:
    """Subprocess driver for the local Docker CLI."""

    def __init__(self, docker: str) -> None:
        self._docker = docker
        self._sequence = 0

    def _name(self, label: str) -> str:
        self._sequence += 1
        return f"eggpool-qualify-{os.getpid()}-{label}-{self._sequence}"

    def _run(
        self,
        arguments: Sequence[str],
        *,
        timeout: float,
        input_text: str | None = None,
    ) -> subprocess.CompletedProcess[str]:
        command = [self._docker, *arguments]
        try:
            return subprocess.run(
                command,
                input=input_text,
                capture_output=True,
                text=True,
                timeout=timeout,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise QualificationError(
                "bounded container runtime command failed"
            ) from error

    def inspect_image(self, image: str) -> Mapping[str, Any]:
        result = self._run(("image", "inspect", image), timeout=30.0)
        if result.returncode != 0:
            raise QualificationError(
                f"container image could not be inspected (exit {result.returncode})"
            )
        try:
            parsed: object = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise QualificationError(
                "container image inspection was not JSON"
            ) from error
        if not isinstance(parsed, list) or not parsed:
            raise QualificationError("container image inspection was empty")
        first: object = cast("list[object]", parsed)[0]
        return _mapping(first, "container image inspection")

    def export_rootfs(self, image: str, platform: str, output: Path) -> None:
        name = self._name("export")
        create = self._run(
            (
                "create",
                "--name",
                name,
                "--platform",
                platform,
                "--entrypoint",
                EXPECTED_ENTRYPOINT[0],
                image,
                "version",
            ),
            timeout=60.0,
        )
        if create.returncode != 0:
            raise QualificationError(
                "container rootfs export container could not be created "
                f"(exit {create.returncode})"
            )
        try:
            output.parent.mkdir(parents=True, exist_ok=True)
            export = self._run(("export", "--output", str(output), name), timeout=120.0)
            if export.returncode != 0:
                raise QualificationError(
                    f"container rootfs could not be exported (exit {export.returncode})"
                )
        finally:
            removal = self._run(("rm", "--force", name), timeout=30.0)
            if removal.returncode != 0:
                raise QualificationError("container rootfs export cleanup failed")

    def run_ephemeral(
        self,
        *,
        image: str,
        platform: str,
        user: str,
        mounts: Sequence[str],
        command: Sequence[str] | None,
        input_text: str | None = None,
        timeout: float = 30.0,
    ) -> EphemeralResult:
        name = self._name("oneoff")
        arguments: list[str] = [
            "run",
            "--rm",
            "--name",
            name,
            "--platform",
            platform,
            "--user",
            user,
            *mounts,
            image,
        ]
        if command is not None:
            arguments.extend(command)
        try:
            result = self._run(arguments, timeout=timeout, input_text=input_text)
        except QualificationError:
            self._force_remove(name)
            raise
        return EphemeralResult(
            returncode=result.returncode,
            stdout=result.stdout,
            stderr=result.stderr,
        )

    def start_server(
        self,
        *,
        image: str,
        platform: str,
        user: str,
        mounts: Sequence[str],
        host_port: int,
        name: str,
    ) -> None:
        result = self._run(
            (
                "run",
                "--detach",
                "--name",
                name,
                "--platform",
                platform,
                "--user",
                user,
                *mounts,
                "--publish",
                f"127.0.0.1:{host_port}:{host_port}",
                image,
            ),
            timeout=60.0,
        )
        if result.returncode != 0:
            raise QualificationError(
                f"container server could not be started (exit {result.returncode})"
            )

    def stop_container(self, name: str, *, timeout: float = 10.0) -> None:
        result = self._run(
            ("stop", "--time", str(max(1, int(timeout))), name), timeout=timeout + 15.0
        )
        if result.returncode != 0:
            raise QualificationError("container did not accept a bounded stop request")

    def inspect_container(self, name: str) -> Mapping[str, Any]:
        result = self._run(("inspect", name), timeout=30.0)
        if result.returncode != 0:
            raise QualificationError("container state could not be inspected")
        try:
            parsed: object = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise QualificationError(
                "container state inspection was not JSON"
            ) from error
        if not isinstance(parsed, list) or not parsed:
            raise QualificationError("container state inspection was empty")
        first: object = cast("list[object]", parsed)[0]
        return _mapping(first, "container state inspection")

    def remove_container(self, name: str) -> None:
        result = self._run(("rm", "--force", name), timeout=30.0)
        if result.returncode != 0:
            combined = (result.stderr or result.stdout).lower()
            if "no such container" in combined:
                return
            raise QualificationError("container cleanup failed")

    def _force_remove(self, name: str) -> None:
        with contextlib.suppress(QualificationError):
            self._run(("rm", "--force", name), timeout=20.0)


def runtime_unavailable_reason() -> str | None:
    """Return a bounded reason when Docker is unavailable on this host."""
    docker = shutil.which("docker")
    if docker is None:
        return "docker executable not found"
    try:
        result = subprocess.run(
            [docker, "info"],
            capture_output=True,
            text=True,
            timeout=10.0,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired):
        return "docker daemon unavailable"
    if result.returncode != 0:
        return "docker daemon unavailable"
    return None


def _emit(result: Mapping[str, Any], output: Path | None) -> None:
    text = json.dumps(result, sort_keys=True)
    if output is not None:
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(text + "\n", encoding="utf-8")
    print(text)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument(
        "--platform", choices=sorted(SUPPORTED_PLATFORMS), required=True
    )
    parser.add_argument("--raw-artifact", type=Path, required=True)
    parser.add_argument("--revision")
    parser.add_argument("--expected-uid", type=int, default=EXPECTED_UID)
    parser.add_argument("--expected-gid", type=int, default=EXPECTED_GID)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--require-runtime", action="store_true")
    args = parser.parse_args(argv)
    unavailable = runtime_unavailable_reason()
    if unavailable is not None:
        if args.require_runtime:
            print(
                "container qualification failed: container runtime unavailable "
                f"({unavailable})",
                file=sys.stderr,
            )
            return 1
        skipped = {
            "status": "skipped",
            "reason": unavailable,
            "version": args.version,
            "platform": args.platform,
        }
        try:
            _emit(skipped, args.output)
        except OSError:
            print(
                "container qualification result could not be written", file=sys.stderr
            )
            return 1
        return 0
    docker = shutil.which("docker")
    if docker is None:
        print(
            "container qualification failed: container runtime unavailable",
            file=sys.stderr,
        )
        return 1
    runtime = DockerCli(docker)
    try:
        with tempfile.TemporaryDirectory(
            prefix="eggpool-container-qualify-"
        ) as temporary:
            result = run_qualification(
                runtime,
                http_get,
                image=args.image,
                version=args.version,
                platform=args.platform,
                raw_artifact=args.raw_artifact.resolve(),
                revision=args.revision,
                work_root=Path(temporary),
                expected_uid=args.expected_uid,
                expected_gid=args.expected_gid,
            )
            _emit(result, args.output)
        return 0
    except (QualificationError, OSError) as error:
        print(f"container qualification failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
