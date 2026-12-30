"""Deterministic OCI container packaging, qualification, and publication tests."""

from __future__ import annotations

import copy
import hashlib
import io
import json
import stat
import tarfile
import tomllib
from pathlib import Path

import pytest

from scripts import publish_container_image as publish_module
from scripts import qualify_container_image as qualify_module
from scripts.prepare_container_context import (
    ContainerContextError,
    manifest_raw_artifact,
    stage_context,
)
from scripts.prepare_container_context import (
    main as prepare_main,
)
from scripts.publish_container_image import (
    PublicationError,
    _manifest_artifact,
    _verify_loaded_image,
    image_references,
    load_manifest,
    load_qualification,
    local_image_reference,
    publish_images,
    validate_index_inspection,
)
from scripts.publish_container_image import (
    main as publish_main,
)
from scripts.qualify_container_image import (
    EXPECTED_GID,
    EXPECTED_UID,
    SYNTHETIC_BOOTSTRAP_PASSWORD,
    EphemeralResult,
    HttpResponse,
    QualificationError,
    build_container_config,
    container_mounts,
    inspect_rootfs_tar,
    run_qualification,
    validate_image_inspection,
    wait_for_readiness,
)
from scripts.qualify_container_image import (
    main as qualify_main,
)
from scripts.validate_release_workflow import (
    WorkflowValidationError,
    job_blocks,
    validate_container_definition,
    validate_workflow_text,
)

ROOT = Path(__file__).parents[2]
DOCKERFILE = ROOT / "packaging/container/Dockerfile"
COMPOSE = ROOT / "deploy/compose.yaml"
WORKFLOW = ROOT / ".github/workflows/release.yml"
BASE_DIGEST = "sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f"


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _write_manifest(
    tmp_path: Path, *, version: str = "0.9.0"
) -> tuple[dict[str, object], Path, Path]:
    raw_dir = tmp_path / "raw"
    raw_dir.mkdir()
    artifacts: list[dict[str, object]] = []
    for target in ("linux-x86_64", "linux-aarch64"):
        data = f"raw-binary-{target}".encode()
        name = f"eggpool-{version}-{target}"
        (raw_dir / name).write_bytes(data)
        artifacts.append(
            {
                "kind": "eggpool",
                "product_target": target,
                "raw": {"filename": name, "sha256": _sha256(data)},
            }
        )
    manifest: dict[str, object] = {
        "release_version": version,
        "source_commit": "a" * 40,
        "artifacts": artifacts,
    }
    manifest_path = tmp_path / "manifest.json"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    return manifest, manifest_path, raw_dir


def test_dockerfile_matches_the_container_definition_contract() -> None:
    summary = validate_container_definition(DOCKERFILE.read_text(encoding="utf-8"))
    assert summary == {
        "base": "gcr.io/distroless/cc-debian12:nonroot",
        "digest": BASE_DIGEST,
        "uid": "65532",
        "gid": "65532",
        "entrypoint": ["/usr/local/bin/eggpool"],
        "cmd": ["serve", "--verbose"],
    }


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (
            lambda text: text.replace(f"@{BASE_DIGEST}", "", 1),
            "immutable digest",
        ),
        (
            lambda text: text + "\nFROM busybox@sha256:" + "0" * 64 + "\n",
            "exactly one digest-pinned base image",
        ),
        (
            lambda text: text.replace("USER 65532:65532", "USER 0:0", 1),
            "unexpected USER declaration",
        ),
        (
            lambda text: text + "\nRUN echo hello\n",
            "must not run commands or add downloads",
        ),
        (
            lambda text: text + "\nADD payload /tmp/payload\n",
            "must not run commands or add downloads",
        ),
        (
            lambda text: text + '\nSHELL ["/bin/sh", "-c"]\n',
            "must not run commands or add downloads",
        ),
        (
            lambda text: text + '\nHEALTHCHECK CMD ["/usr/local/bin/eggpool"]\n',
            "must not run commands or add downloads",
        ),
        (
            lambda text: text + "\nENV OPENAI_API_KEY=secret\n",
            "must not bake a credential",
        ),
        (
            lambda text: text + "\nENV DEBUG=http://curl.example\n",
            "shell, downloader, or package manager",
        ),
        (
            lambda text: text.replace(
                "COPY --chmod=0755 eggpool /usr/local/bin/eggpool",
                "COPY --chmod=0755 config.toml /etc/eggpool/config.toml",
                1,
            ),
            "copy only the raw executable and data seed",
        ),
        (
            lambda text: text.replace("EXPOSE 11300", "", 1),
            "unexpected EXPOSE declaration",
        ),
        (
            lambda text: text.replace('CMD ["serve", "--verbose"]', 'CMD ["serve"]', 1),
            "unexpected CMD declaration",
        ),
        (
            lambda text: text.replace(
                'ENTRYPOINT ["/usr/local/bin/eggpool"]',
                'ENTRYPOINT ["/usr/local/bin/other"]',
                1,
            ),
            "unexpected ENTRYPOINT declaration",
        ),
        (
            lambda text: text.replace("ARG EGGPOOL_REVISION=unknown\n", "", 1),
            "missing release identity build arguments",
        ),
        (
            lambda text: text.replace(
                'org.opencontainers.image.version="${EGGPOOL_VERSION}"',
                'org.opencontainers.image.version="0.9.0"',
                1,
            ),
            "version label must derive",
        ),
        (
            lambda text: text.replace(
                '      org.opencontainers.image.licenses="MIT" \\\n', "", 1
            ),
            "missing OCI labels",
        ),
        (
            lambda text: text.replace("\n", "\t\n", 1),
            "must not use tabs",
        ),
        (
            lambda text: text.replace(
                "XDG_DATA_HOME=/var/lib/eggpool/.local/share",
                "XDG_DATA_HOME=/tmp/share",
                1,
            ),
            "runtime environment is missing",
        ),
    ],
)
def test_dockerfile_rejects_contract_mutations(mutation: object, message: str) -> None:
    text = DOCKERFILE.read_text(encoding="utf-8")
    mutated = mutation(text)  # type: ignore[operator]
    assert mutated != text
    with pytest.raises(WorkflowValidationError, match=message):
        validate_container_definition(mutated)


def _compose_code_lines() -> list[str]:
    return [
        line
        for line in COMPOSE.read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.lstrip().startswith("#")
    ]


def test_compose_reference_is_a_least_privilege_single_service_deployment() -> None:
    code_lines = _compose_code_lines()
    code = "\n".join(code_lines)
    for expected in (
        "image: ${EGGPOOL_IMAGE:?set EGGPOOL_IMAGE to the exact eggpool version"
        " tag or digest}",
        'user: "65532:65532"',
        "restart: unless-stopped",
        "read_only: true",
        "cap_drop:",
        "- ALL",
        "security_opt:",
        "- no-new-privileges:true",
        "tmpfs:",
        "- /tmp",
        "EGGPOOL_CONFIG: /etc/eggpool/config.toml",
        'command: ["serve", "--verbose"]',
        '- "127.0.0.1:11300:11300"',
        "type: bind",
        "source: /etc/eggpool",
        "target: /etc/eggpool",
        "read_only: true",
        "type: volume",
        "source: eggpool-data",
        "target: /var/lib/eggpool",
    ):
        assert expected in code
    services_start = code_lines.index("services:")
    volumes_start = code_lines.index("volumes:")
    service_keys = [
        line.strip()[:-1]
        for line in code_lines[services_start + 1 : volumes_start]
        if line.startswith("  ") and not line.startswith("    ") and line.endswith(":")
    ]
    assert service_keys == ["eggpool"]
    assert "healthcheck:" not in code
    assert ":latest" not in code
    lowered = code.lower()
    for forbidden in (
        "privileged: true",
        "network_mode: host",
        "postgres",
        "postgresql",
        "nginx",
        "traefik",
        "caddy",
        "haproxy",
        "acme",
        "certbot",
        "password",
        "api_key",
        "secret",
        "token",
    ):
        assert forbidden not in lowered


def test_prepare_container_context_stages_exact_bytes(tmp_path: Path) -> None:
    _manifest_data, manifest_path, raw_dir = _write_manifest(tmp_path)
    output = tmp_path / "context"
    result = stage_context(
        manifest_path=manifest_path,
        raw_dir=raw_dir,
        version="0.9.0",
        target_class="linux-x86_64",
        output=output,
    )
    raw_bytes = (raw_dir / "eggpool-0.9.0-linux-x86_64").read_bytes()
    assert result == {
        "status": "pass",
        "target_class": "linux-x86_64",
        "platform": "linux/amd64",
        "raw_filename": "eggpool-0.9.0-linux-x86_64",
        "raw_sha256": _sha256(raw_bytes),
        "context": str(output),
    }
    staged = output / "eggpool"
    assert staged.read_bytes() == raw_bytes
    assert stat.S_IMODE(staged.stat().st_mode) == 0o755
    assert (output / "data" / ".keep").is_file()
    assert (output / "data" / ".keep").read_bytes() == b""
    assert sorted(path.name for path in output.iterdir()) == ["data", "eggpool"]


def test_prepare_container_context_maps_arm64_and_cleans_stale_output(
    tmp_path: Path,
) -> None:
    _manifest_data, manifest_path, raw_dir = _write_manifest(tmp_path)
    output = tmp_path / "context"
    output.mkdir()
    (output / "stale.txt").write_text("stale", encoding="utf-8")
    result = stage_context(
        manifest_path=manifest_path,
        raw_dir=raw_dir,
        version="0.9.0",
        target_class="linux-aarch64",
        output=output,
    )
    assert result["platform"] == "linux/arm64"
    assert not (output / "stale.txt").exists()
    assert sorted(path.name for path in output.iterdir()) == ["data", "eggpool"]
    output_file = tmp_path / "context-file"
    output_file.write_text("file", encoding="utf-8")
    stage_context(
        manifest_path=manifest_path,
        raw_dir=raw_dir,
        version="0.9.0",
        target_class="linux-x86_64",
        output=output_file,
    )
    assert output_file.is_dir()


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (
            lambda manifest: manifest.update({"release_version": "0.8.3"}),
            "version disagrees",
        ),
        (
            lambda manifest: manifest.update({"artifacts": []}),
            "no raw artifact",
        ),
        (
            lambda manifest: manifest.update({"artifacts": "bad"}),
            "no artifact list",
        ),
        (
            lambda manifest: manifest["artifacts"][0]["raw"].update(
                {"filename": "eggpool-0.9.0-linux-aarch64"}
            ),
            "filename disagrees",
        ),
        (
            lambda manifest: manifest["artifacts"][0]["raw"].update({"sha256": "abc"}),
            "SHA-256 is invalid",
        ),
        (
            lambda manifest: manifest["artifacts"][0]["raw"].update(
                {"sha256": "g" * 64}
            ),
            "SHA-256 is invalid",
        ),
        (
            lambda manifest: manifest["artifacts"][0].pop("raw"),
            "raw entry is missing",
        ),
    ],
)
def test_manifest_raw_artifact_rejects_invalid_entries(
    mutation: object, message: str
) -> None:
    manifest: dict[str, object] = {
        "release_version": "0.9.0",
        "artifacts": [
            {
                "kind": "eggpool",
                "product_target": "linux-x86_64",
                "raw": {
                    "filename": "eggpool-0.9.0-linux-x86_64",
                    "sha256": "A" * 64,
                },
            }
        ],
    }
    mutation(manifest)  # type: ignore[operator]
    with pytest.raises(ContainerContextError, match=message):
        manifest_raw_artifact(manifest, version="0.9.0", target_class="linux-x86_64")


def test_manifest_raw_artifact_accepts_uppercase_digest() -> None:
    manifest: dict[str, object] = {
        "release_version": "0.9.0",
        "artifacts": [
            {
                "kind": "eggpool",
                "product_target": "linux-x86_64",
                "raw": {
                    "filename": "eggpool-0.9.0-linux-x86_64",
                    "sha256": "A" * 64,
                },
            }
        ],
    }
    filename, digest = manifest_raw_artifact(
        manifest, version="0.9.0", target_class="linux-x86_64"
    )
    assert filename == "eggpool-0.9.0-linux-x86_64"
    assert digest == "a" * 64


def test_prepare_container_context_rejects_invalid_inputs(tmp_path: Path) -> None:
    _manifest_data, manifest_path, raw_dir = _write_manifest(tmp_path)
    output = tmp_path / "context"
    with pytest.raises(ContainerContextError, match="unsupported container target"):
        stage_context(
            manifest_path=manifest_path,
            raw_dir=raw_dir,
            version="0.9.0",
            target_class="windows-x86_64",
            output=output,
        )
    with pytest.raises(ContainerContextError, match="version is missing"):
        stage_context(
            manifest_path=manifest_path,
            raw_dir=raw_dir,
            version="0.9 .0",
            target_class="linux-x86_64",
            output=output,
        )
    with pytest.raises(ContainerContextError, match="version disagrees"):
        stage_context(
            manifest_path=manifest_path,
            raw_dir=raw_dir,
            version="0.8.3",
            target_class="linux-x86_64",
            output=output,
        )
    with pytest.raises(ContainerContextError, match="could not be read"):
        stage_context(
            manifest_path=tmp_path / "missing.json",
            raw_dir=raw_dir,
            version="0.9.0",
            target_class="linux-x86_64",
            output=output,
        )
    bad_manifest = tmp_path / "bad-manifest.json"
    bad_manifest.write_text("[]", encoding="utf-8")
    with pytest.raises(ContainerContextError, match="not an object"):
        stage_context(
            manifest_path=bad_manifest,
            raw_dir=raw_dir,
            version="0.9.0",
            target_class="linux-x86_64",
            output=output,
        )
    (raw_dir / "eggpool-0.9.0-linux-x86_64").unlink()
    with pytest.raises(ContainerContextError, match="missing from the bundle"):
        stage_context(
            manifest_path=manifest_path,
            raw_dir=raw_dir,
            version="0.9.0",
            target_class="linux-x86_64",
            output=output,
        )
    raw_dir_same = tmp_path / "raw-same"
    raw_dir_same.mkdir()
    (raw_dir_same / "eggpool-0.9.0-linux-x86_64").write_bytes(b"tampered")
    with pytest.raises(ContainerContextError, match="digest disagrees"):
        stage_context(
            manifest_path=manifest_path,
            raw_dir=raw_dir_same,
            version="0.9.0",
            target_class="linux-x86_64",
            output=output,
        )


def test_prepare_container_context_cli(tmp_path: Path, capsys: object) -> None:
    _manifest_data, manifest_path, raw_dir = _write_manifest(tmp_path)
    output = tmp_path / "context"
    code = prepare_main(
        [
            "--manifest",
            str(manifest_path),
            "--raw-dir",
            str(raw_dir),
            "--version",
            "0.9.0",
            "--target-class",
            "linux-x86_64",
            "--output",
            str(output),
        ]
    )
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert code == 0
    result = json.loads(captured.out)
    assert result["status"] == "pass"
    assert captured.err == ""
    code = prepare_main(
        [
            "--manifest",
            str(manifest_path),
            "--raw-dir",
            str(raw_dir),
            "--version",
            "0.8.3",
            "--target-class",
            "linux-x86_64",
            "--output",
            str(output),
        ]
    )
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert code == 1
    assert "container build context staging failed" in captured.err
    assert captured.out == ""


def _valid_inspection(
    *,
    version: str = "0.9.0",
    revision: str = "a" * 40,
    platform: str = "linux/amd64",
) -> dict[str, object]:
    return {
        "Id": "sha256:" + "b" * 64,
        "Os": "linux",
        "Architecture": "amd64" if platform == "linux/amd64" else "arm64",
        "Config": {
            "User": "65532:65532",
            "Entrypoint": ["/usr/local/bin/eggpool"],
            "Cmd": ["serve", "--verbose"],
            "WorkingDir": "/var/lib/eggpool",
            "Env": [
                "EGGPOOL_CONFIG=/etc/eggpool/config.toml",
                "HOME=/var/lib/eggpool",
                "XDG_CONFIG_HOME=/var/lib/eggpool/.config",
                "XDG_DATA_HOME=/var/lib/eggpool/.local/share",
                "XDG_STATE_HOME=/var/lib/eggpool/.local/state",
                "XDG_RUNTIME_DIR=/var/lib/eggpool/run",
            ],
            "ExposedPorts": {"11300/tcp": {}},
            "Labels": {
                "org.opencontainers.image.title": "EggPool",
                "org.opencontainers.image.version": version,
                "org.opencontainers.image.revision": revision,
                "org.opencontainers.image.licenses": "MIT",
                "org.opencontainers.image.source": "https://github.com/eggstack/eggpool",
            },
        },
    }


def test_validate_image_inspection_accepts_valid_images() -> None:
    result = validate_image_inspection(
        _valid_inspection(),
        version="0.9.0",
        revision="a" * 40,
        platform="linux/amd64",
    )
    assert result == {
        "image_id": "sha256:" + "b" * 64,
        "uid": "65532",
        "gid": "65532",
        "version_label": "0.9.0",
        "revision_label": "a" * 40,
    }
    arm = validate_image_inspection(
        _valid_inspection(platform="linux/arm64"),
        version="0.9.0",
        revision=None,
        platform="linux/arm64",
    )
    assert arm["revision_label"] == "a" * 40


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (lambda value: value.update({"Os": "windows"}), "platform disagrees"),
        (
            lambda value: value["Config"].update({"User": "root"}),
            "numeric UID:GID",
        ),
        (
            lambda value: value["Config"].update({"User": "65532"}),
            "numeric UID:GID",
        ),
        (
            lambda value: value["Config"].update({"User": "0:0"}),
            "fixed non-root identity",
        ),
        (
            lambda value: value["Config"].update({"User": "65532:65533"}),
            "fixed non-root identity",
        ),
        (
            lambda value: value["Config"].update({"Entrypoint": ["/bin/other"]}),
            "entrypoint is not the EggPool executable",
        ),
        (
            lambda value: value["Config"].update({"Cmd": ["serve"]}),
            "default command is not serve --verbose",
        ),
        (
            lambda value: value["Config"].update({"WorkingDir": "/"}),
            "working directory is not the data volume",
        ),
        (
            lambda value: value["Config"].update(
                {"Healthcheck": {"Test": ["CMD", "/usr/local/bin/eggpool"]}}
            ),
            "in-container healthcheck",
        ),
        (
            lambda value: value["Config"].update({"Healthcheck": "bad"}),
            "healthcheck is malformed",
        ),
        (
            lambda value: value["Config"].update({"Env": []}),
            "does not bake the config path",
        ),
        (
            lambda value: value["Config"].update(
                {
                    "Env": [
                        "HOME=/tmp" if entry.startswith("HOME=") else entry
                        for entry in value["Config"]["Env"]
                    ]
                }
            ),
            "HOME is not the data volume",
        ),
        (
            lambda value: value["Config"]["Env"].append("API_TOKEN=leak"),
            "credential-like environment value",
        ),
        (
            lambda value: value["Config"].update(
                {
                    "Env": [
                        "XDG_DATA_HOME=/tmp/data"
                        if entry.startswith("XDG_DATA_HOME=")
                        else entry
                        for entry in value["Config"]["Env"]
                    ]
                }
            ),
            "XDG path leaves the data volume",
        ),
        (
            lambda value: value["Config"].update({"ExposedPorts": {}}),
            "does not expose the standard listener",
        ),
        (
            lambda value: value["Config"]["Labels"].pop(
                "org.opencontainers.image.licenses"
            ),
            "label is missing",
        ),
        (
            lambda value: value["Config"]["Labels"].update(
                {"org.opencontainers.image.version": "0.8.3"}
            ),
            "version label disagrees",
        ),
        (
            lambda value: value["Config"]["Labels"].update(
                {"org.opencontainers.image.revision": "b" * 40}
            ),
            "revision label disagrees",
        ),
        (lambda value: value.update({"Id": "not-a-digest"}), "pinned digest"),
        (lambda value: value.pop("Config"), "config is missing or malformed"),
    ],
)
def test_validate_image_inspection_rejects_mutations(
    mutation: object, message: str
) -> None:
    inspection = _valid_inspection()
    mutation(inspection)  # type: ignore[operator]
    with pytest.raises(QualificationError, match=message):
        validate_image_inspection(
            inspection,
            version="0.9.0",
            revision="a" * 40,
            platform="linux/amd64",
        )


def test_validate_image_inspection_rejects_bad_expected_values() -> None:
    with pytest.raises(QualificationError, match="unsupported container platform"):
        validate_image_inspection(
            _valid_inspection(),
            version="0.9.0",
            revision=None,
            platform="linux/riscv64",
        )
    with pytest.raises(
        QualificationError, match="expected release version is malformed"
    ):
        validate_image_inspection(
            _valid_inspection(),
            version="v0.9.0",
            revision=None,
            platform="linux/amd64",
        )
    arm = _valid_inspection(platform="linux/arm64")
    with pytest.raises(QualificationError, match="platform disagrees"):
        validate_image_inspection(
            arm,
            version="0.9.0",
            revision=None,
            platform="linux/amd64",
        )


def _write_rootfs(
    path: Path,
    *,
    raw_data: bytes = b"exact-raw-binary",
    executable_data: bytes | None = None,
    executable_mode: int = 0o755,
    data_mode: int = 0o755,
    data_uid: int = EXPECTED_UID,
    data_gid: int = EXPECTED_GID,
    include_data_dir: bool = True,
    extras: list[tuple[str, bytes]] | None = None,
) -> None:
    def add_directory(
        archive: tarfile.TarFile,
        name: str,
        *,
        mode: int = 0o755,
        uid: int = 0,
        gid: int = 0,
    ) -> None:
        info = tarfile.TarInfo(name)
        info.type = tarfile.DIRTYPE
        info.mode = mode
        info.uid = uid
        info.gid = gid
        archive.addfile(info)

    def add_file(
        archive: tarfile.TarFile,
        name: str,
        data: bytes,
        *,
        mode: int = 0o644,
        uid: int = 0,
        gid: int = 0,
    ) -> None:
        info = tarfile.TarInfo(name)
        info.size = len(data)
        info.mode = mode
        info.uid = uid
        info.gid = gid
        archive.addfile(info, io.BytesIO(data))

    with tarfile.open(path, "w") as archive:
        if include_data_dir:
            add_directory(
                archive,
                "var/lib/eggpool",
                mode=data_mode,
                uid=data_uid,
                gid=data_gid,
            )
            add_file(
                archive,
                "var/lib/eggpool/.keep",
                b"",
                uid=data_uid,
                gid=data_gid,
            )
        add_directory(archive, "usr/local/bin")
        add_file(
            archive,
            "usr/local/bin/eggpool",
            raw_data if executable_data is None else executable_data,
            mode=executable_mode,
        )
        for name, data in extras or []:
            add_file(archive, name, data)


def test_inspect_rootfs_tar_accepts_exact_binary(tmp_path: Path) -> None:
    raw = tmp_path / "raw-eggpool"
    raw_bytes = b"exact-raw-binary"
    raw.write_bytes(raw_bytes)
    archive_path = tmp_path / "rootfs.tar"
    _write_rootfs(archive_path, raw_data=raw_bytes)
    result = inspect_rootfs_tar(archive_path, raw_artifact=raw)
    assert result == {
        "raw_sha256": _sha256(raw_bytes),
        "executable_sha256": _sha256(raw_bytes),
        "uid": "65532",
        "gid": "65532",
        "shell": "absent",
        "package_manager": "absent",
        "baked_config": "absent",
        "baked_database": "absent",
    }


@pytest.mark.parametrize(
    ("options", "message"),
    [
        ({"extras": [("bin/sh", b"shell")]}, "shell or download/package tool"),
        ({"extras": [("usr/bin/curl", b"curl")]}, "shell or download/package tool"),
        (
            {"extras": [("etc/eggpool/config.toml", b"config")]},
            "bakes configuration",
        ),
        ({"extras": [("app/.env", b"secret")]}, "baked environment file"),
        (
            {"extras": [("app/.env.production", b"secret")]},
            "baked environment file",
        ),
        (
            {"extras": [("var/lib/eggpool/usage.sqlite3", b"db")]},
            "baked database file",
        ),
        (
            {"extras": [("var/lib/eggpool/state.json", b"state")]},
            "baked state under the data volume",
        ),
        ({"executable_data": b"different"}, "executable digest disagrees"),
        ({"executable_mode": 0o644}, "executable mode is not 0755"),
        ({"include_data_dir": False}, "no writable data directory"),
        ({"data_uid": 0}, "data directory is not owned by the fixed user"),
        ({"data_gid": 0}, "data directory is not owned by the fixed user"),
        ({"data_mode": 0o555}, "data directory is not owner-writable"),
    ],
)
def test_inspect_rootfs_tar_rejects_baked_or_mismatched_content(
    tmp_path: Path, options: object, message: str
) -> None:
    raw = tmp_path / "raw-eggpool"
    raw.write_bytes(b"exact-raw-binary")
    archive_path = tmp_path / "rootfs.tar"
    _write_rootfs(archive_path, **options)  # type: ignore[arg-type]
    with pytest.raises(QualificationError, match=message):
        inspect_rootfs_tar(archive_path, raw_artifact=raw)


def test_inspect_rootfs_tar_rejects_missing_or_invalid_inputs(tmp_path: Path) -> None:
    raw = tmp_path / "raw-eggpool"
    raw.write_bytes(b"exact-raw-binary")
    archive_path = tmp_path / "rootfs.tar"
    _write_rootfs(archive_path)
    with pytest.raises(QualificationError, match="raw release artifact is missing"):
        inspect_rootfs_tar(archive_path, raw_artifact=tmp_path / "missing")
    missing_executable = tmp_path / "no-executable.tar"
    with tarfile.open(missing_executable, "w") as archive:
        info = tarfile.TarInfo("var/lib/eggpool")
        info.type = tarfile.DIRTYPE
        info.mode = 0o755
        info.uid = EXPECTED_UID
        info.gid = EXPECTED_GID
        archive.addfile(info)
    with pytest.raises(QualificationError, match="no EggPool executable"):
        inspect_rootfs_tar(missing_executable, raw_artifact=raw)
    invalid = tmp_path / "invalid.tar"
    invalid.write_text("not a tar archive", encoding="utf-8")
    with pytest.raises(QualificationError, match="rootfs could not be read"):
        inspect_rootfs_tar(invalid, raw_artifact=raw)


def test_build_container_config_is_loopback_and_offline() -> None:
    config = tomllib.loads(build_container_config(18080))
    assert config["server"] == {"host": "0.0.0.0", "port": 18080}
    assert config["database"] == {"path": "usage.sqlite3"}
    assert config["models"] == {"startup_refresh": True}
    provider = config["providers"]["provider-a"]
    assert provider["id"] == "provider-a"
    assert provider["base_url"] == "http://127.0.0.1:9/v1"
    assert provider["protocols"] == ["openai"]
    assert provider["auth"] == {"mode": "none"}
    assert provider["models_endpoint"] == {
        "method": "DISABLED",
        "path": "/models",
        "required": False,
    }
    assert provider["accounts"] == [{"name": "account-a", "enabled": True}]
    assert provider["static_models"] == [
        {
            "id": "container-smoke-model",
            "protocol": "openai",
            "max_context_tokens": 4096,
            "max_input_tokens": 4096,
            "max_output_tokens": 64,
        }
    ]
    with pytest.raises(QualificationError, match="port is invalid"):
        build_container_config(0)
    with pytest.raises(QualificationError, match="port is invalid"):
        build_container_config(65536)


def test_container_mounts_are_read_only_config_and_writable_data(
    tmp_path: Path,
) -> None:
    config_dir = tmp_path / "config"
    data_dir = tmp_path / "data"
    assert container_mounts(config_dir, data_dir) == (
        "--mount",
        f"type=bind,source={config_dir},target=/etc/eggpool,readonly",
        "--mount",
        f"type=bind,source={data_dir},target=/var/lib/eggpool",
    )


def _health_response(status: int = 200) -> HttpResponse:
    return HttpResponse(
        status=status,
        content_type="application/json",
        headers={},
        body='{"status":"ok"}' if status == 200 else '{"status":"unavailable"}',
    )


def test_wait_for_readiness_polls_both_phases_without_fixed_sleeps() -> None:
    responses = [
        _health_response(503),
        _health_response(200),
        _health_response(503),
        _health_response(200),
        _health_response(200),
    ]
    calls: list[str] = []

    def probe(_port: int, path: str, _timeout: float) -> HttpResponse:
        calls.append(path)
        return responses.pop(0)

    wait_for_readiness(probe, 11300, deadline_seconds=2.0)
    assert calls == [
        "/v1/healthz",
        "/v1/healthz",
        "/v1/readyz",
        "/v1/healthz",
        "/v1/readyz",
    ]
    immediate_calls: list[str] = []

    def immediate(_port: int, path: str, _timeout: float) -> HttpResponse:
        immediate_calls.append(path)
        return _health_response(200)

    wait_for_readiness(immediate, 11300, deadline_seconds=1.0)
    assert immediate_calls == ["/v1/healthz", "/v1/readyz"]


def test_wait_for_readiness_bounds_failure_phases() -> None:
    with pytest.raises(QualificationError, match="healthz status 503"):
        wait_for_readiness(
            lambda _port, _path, _timeout: _health_response(503),
            11300,
            deadline_seconds=0.0,
        )
    with pytest.raises(QualificationError, match="readyz status 503"):

        def ready_fail(port: int, path: str, timeout: float) -> HttpResponse:
            return (
                _health_response(200)
                if path == "/v1/healthz"
                else _health_response(503)
            )

        wait_for_readiness(ready_fail, 11300, deadline_seconds=0.0)
    with pytest.raises(QualificationError, match="connection unavailable"):

        def unreachable(port: int, path: str, timeout: float) -> HttpResponse:
            raise QualificationError("container HTTP probe was unavailable")

        wait_for_readiness(unreachable, 11300, deadline_seconds=0.0)


class _FakeRuntime:
    def __init__(
        self,
        *,
        raw_artifact: Path,
        version: str = "0.9.0",
        revision: str = "a" * 40,
        platform: str = "linux/amd64",
        image: str = "eggpool-ci:0.9.0-linux-amd64",
    ) -> None:
        self.raw_artifact = raw_artifact
        self.version = version
        self.revision = revision
        self.platform = platform
        self.image = image
        self.inspection = _valid_inspection(
            version=version, revision=revision, platform=platform
        )
        self.calls: list[tuple[object, ...]] = []
        self.ephemeral_calls: list[tuple[object, ...]] = []
        self.start_names: list[str] = []
        self.remove_names: list[str] = []
        self.version_returncode = 0
        self.version_stdout = version
        self.check_config_returncode = 0
        self.bootstrap_returncode = 0
        self.users_returncode = 0
        self.users_stdout = "release-admin\tadmin\n"
        self.missing_returncode = 1
        self.missing_stdout = ""
        self.missing_stderr = ""
        self.unreadable_check_returncode = 1
        self.unreadable_stdout = ""
        self.unreadable_stderr = ""
        self.mutate_config = False
        self.mutate_config_file = False
        self.write_database = True
        self.state_sequence: list[dict[str, object]] = []
        self.fail_second_start = False
        self.remove_failures = 0
        self.probe_error: BaseException | None = None

    def inspect_image(self, image: str) -> dict[str, object]:
        self.calls.append(("inspect_image", image))
        return self.inspection

    def export_rootfs(self, image: str, platform: str, output: Path) -> None:
        self.calls.append(("export_rootfs", image, platform, str(output)))
        _write_rootfs(output, raw_data=self.raw_artifact.read_bytes())

    def run_ephemeral(
        self,
        *,
        image: str,
        platform: str,
        user: str,
        mounts: object,
        command: object,
        input_text: str | None = None,
        timeout: float = 30.0,
    ) -> EphemeralResult:
        command_tuple = tuple(command) if command is not None else None  # type: ignore[arg-type]
        self.calls.append(("run_ephemeral", command_tuple, input_text))
        self.ephemeral_calls.append(
            (command_tuple, tuple(mounts), user, input_text)  # type: ignore[arg-type]
        )
        if command is None:
            return EphemeralResult(
                self.missing_returncode, self.missing_stdout, self.missing_stderr
            )
        assert command_tuple is not None
        if command_tuple == ("version",):
            return EphemeralResult(self.version_returncode, self.version_stdout, "")
        if "check-config" in command_tuple:
            source = _mount_source(tuple(mounts), "/etc/eggpool")  # type: ignore[arg-type]
            if "unreadable-config" in source.name:
                return EphemeralResult(
                    self.unreadable_check_returncode,
                    self.unreadable_stdout,
                    self.unreadable_stderr,
                )
            return EphemeralResult(self.check_config_returncode, "", "")
        if "bootstrap" in command_tuple:
            return EphemeralResult(self.bootstrap_returncode, "", "")
        if "users" in command_tuple and "list" in command_tuple:
            return EphemeralResult(self.users_returncode, self.users_stdout, "")
        raise AssertionError(f"unexpected ephemeral command: {command_tuple!r}")

    def start_server(
        self,
        *,
        image: str,
        platform: str,
        user: str,
        mounts: object,
        host_port: int,
        name: str,
    ) -> None:
        self.start_names.append(name)
        self.calls.append(("start_server", name, host_port, user))
        if self.fail_second_start and len(self.start_names) == 2:
            raise QualificationError("second container start failed")
        mount_list = tuple(mounts)  # type: ignore[arg-type]
        config_dir = _mount_source(mount_list, "/etc/eggpool")
        data_dir = _mount_source(mount_list, "/var/lib/eggpool")
        if self.mutate_config:
            (config_dir / "extra.txt").write_text("unexpected", encoding="utf-8")
        if self.mutate_config_file:
            with (config_dir / "config.toml").open("a", encoding="utf-8") as handle:
                handle.write("# mutated\n")
        if self.write_database:
            (data_dir / "usage.sqlite3").write_bytes(b"sqlite-database")

    def stop_container(self, name: str, *, timeout: float = 10.0) -> None:
        self.calls.append(("stop_container", name, timeout))

    def inspect_container(self, name: str) -> dict[str, object]:
        self.calls.append(("inspect_container", name))
        state = (
            self.state_sequence.pop(0)
            if self.state_sequence
            else {
                "Status": "exited",
                "ExitCode": 0,
                "OOMKilled": False,
                "Pid": 0,
            }
        )
        return {"State": state}

    def remove_container(self, name: str) -> None:
        self.calls.append(("remove_container", name))
        self.remove_names.append(name)
        if self.remove_failures:
            self.remove_failures -= 1
            raise QualificationError("container cleanup failed")


def _mount_source(mounts: tuple[str, ...], target: str) -> Path:
    for value in mounts:
        if f"target={target}" in value:
            parts = dict(part.split("=", 1) for part in value.split(",") if "=" in part)
            return Path(parts["source"])
    raise AssertionError(f"mount target missing: {target}")


def _raw_artifact(tmp_path: Path, data: bytes = b"exact-raw-binary") -> Path:
    path = tmp_path / "eggpool-raw"
    path.write_bytes(data)
    return path


def _ready_probe_calls() -> tuple[list[tuple[int, str]], object]:
    calls: list[tuple[int, str]] = []

    def probe(port: int, path: str, _timeout: float) -> HttpResponse:
        calls.append((port, path))
        return _health_response(200)

    return calls, probe


@pytest.mark.parametrize(
    ("platform", "arch"),
    [("linux/amd64", "amd64"), ("linux/arm64", "arm64")],
)
def test_run_qualification_succeeds_for_both_platforms(
    tmp_path: Path, platform: str, arch: str
) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(
        raw_artifact=raw,
        platform=platform,
        image=f"eggpool-ci:0.9.0-{platform.replace('/', '-')}",
    )
    calls, probe = _ready_probe_calls()
    result = run_qualification(
        runtime,
        probe,  # type: ignore[arg-type]
        image=runtime.image,
        version="0.9.0",
        platform=platform,
        raw_artifact=raw,
        revision="a" * 40,
        work_root=tmp_path / "work",
    )
    raw_digest = _sha256(raw.read_bytes())
    assert result == {
        "status": "pass",
        "image": runtime.image,
        "image_id": "sha256:" + "b" * 64,
        "version": "0.9.0",
        "revision": "a" * 40,
        "platform": platform,
        "raw_sha256": raw_digest,
        "executable_sha256": raw_digest,
        "uid": "65532",
        "gid": "65532",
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
    assert runtime.inspection["Architecture"] == arch
    assert SYNTHETIC_BOOTSTRAP_PASSWORD not in json.dumps(result)
    assert len(runtime.start_names) == 2
    assert len(runtime.remove_names) == 2
    assert [call[1] for call in calls] == [
        "/v1/healthz",
        "/v1/readyz",
        "/v1/healthz",
        "/v1/readyz",
    ]
    assert all(path in ("/v1/healthz", "/v1/readyz") for _, path in calls)
    ephemeral_commands = [entry[0] for entry in runtime.ephemeral_calls]
    assert ephemeral_commands == [
        ("version",),
        ("--config", "/etc/eggpool/config.toml", "check-config"),
        (
            "--config",
            "/etc/eggpool/config.toml",
            "users",
            "bootstrap",
            "release-admin",
            "--password-stdin",
        ),
        ("--config", "/etc/eggpool/config.toml", "users", "list"),
        None,
        ("--config", "/etc/eggpool/config.toml", "check-config"),
    ]
    bootstrap_call = runtime.ephemeral_calls[2]
    assert bootstrap_call[3] == SYNTHETIC_BOOTSTRAP_PASSWORD + "\n"
    assert bootstrap_call[2] == "65532:65532"
    assert any("target=/etc/eggpool,readonly" in mount for mount in bootstrap_call[1])  # type: ignore[union-attr]
    assert any(
        "target=/var/lib/eggpool" in mount and "readonly" not in mount
        for mount in bootstrap_call[1]
    )  # type: ignore[union-attr]
    work_root = tmp_path / "work"
    assert [path.name for path in (work_root / "config").iterdir()] == ["config.toml"]
    assert (work_root / "data" / "usage.sqlite3").is_file()
    assert (work_root / "data" / "usage.sqlite3").read_bytes() == b"sqlite-database"


def test_run_qualification_rejects_invalid_arguments_before_runtime_work(
    tmp_path: Path,
) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match="unsupported container platform"):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/riscv64",
            raw_artifact=raw,
            revision=None,
            work_root=tmp_path / "work",
        )
    with pytest.raises(
        QualificationError, match="expected release version is malformed"
    ):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9",
            platform="linux/amd64",
            raw_artifact=raw,
            revision=None,
            work_root=tmp_path / "work",
        )
    with pytest.raises(QualificationError, match="raw release artifact is missing"):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=tmp_path / "missing",
            revision=None,
            work_root=tmp_path / "work",
        )
    assert runtime.calls == []


def test_run_qualification_rejects_mutated_image_inspection(tmp_path: Path) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    runtime.inspection["Config"]["User"] = "0:0"  # type: ignore[index]
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match="fixed non-root identity"):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
        )
    assert not any(call[0] == "export_rootfs" for call in runtime.calls)


@pytest.mark.parametrize(
    ("attribute", "value", "message"),
    [
        ("version_stdout", "0.8.3", "version command disagrees"),
        ("version_returncode", 1, "version command disagrees"),
        ("check_config_returncode", 2, "check-config failed with exit code 2"),
        ("bootstrap_returncode", 3, "bootstrap failed with exit code 3"),
        ("users_returncode", 1, "persisted administrator was not observable"),
        ("users_stdout", "", "persisted administrator was not observable"),
    ],
)
def test_run_qualification_reports_bounded_ephemeral_failures(
    tmp_path: Path, attribute: str, value: object, message: str
) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    setattr(runtime, attribute, value)
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match=message):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
            ready_deadline=0.0,
        )


def test_run_qualification_rejects_read_only_config_writes(tmp_path: Path) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    runtime.mutate_config = True
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match="wrote to the read-only config mount"):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
        )
    assert runtime.remove_names == runtime.start_names[:1]

    runtime = _FakeRuntime(raw_artifact=raw)
    runtime.mutate_config_file = True
    with pytest.raises(QualificationError, match="modified the read-only config file"):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "second-work",
        )


def test_run_qualification_requires_persisted_database(tmp_path: Path) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    runtime.write_database = False
    _calls, probe = _ready_probe_calls()
    with pytest.raises(
        QualificationError, match="did not write its database under the data volume"
    ):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
        )
    assert runtime.remove_names == runtime.start_names[:1]


@pytest.mark.parametrize(
    ("state", "message"),
    [
        (
            {"Status": "running", "ExitCode": 0, "OOMKilled": False, "Pid": 0},
            "did not exit after SIGTERM",
        ),
        (
            {"Status": "exited", "ExitCode": 137, "OOMKilled": False, "Pid": 0},
            "did not exit cleanly on SIGTERM",
        ),
        (
            {"Status": "exited", "ExitCode": 0, "OOMKilled": True, "Pid": 0},
            "OOM-killed during shutdown",
        ),
        (
            {"Status": "exited", "ExitCode": 0, "OOMKilled": False, "Pid": 77},
            "left a surviving process after shutdown",
        ),
    ],
)
def test_run_qualification_requires_clean_sigterm_shutdown(
    tmp_path: Path, state: dict[str, object], message: str
) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    runtime.state_sequence = [state]
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match=message):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
        )


def test_run_qualification_cleans_up_after_restart_failure(tmp_path: Path) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    runtime.fail_second_start = True
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match="second container start failed"):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
        )
    assert runtime.remove_names[-1] == runtime.start_names[-1]


def test_run_qualification_cleans_up_after_readiness_timeout(tmp_path: Path) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)

    def probe(port: int, path: str, timeout: float) -> HttpResponse:
        return _health_response(503)

    with pytest.raises(QualificationError, match="healthz status 503"):
        run_qualification(
            runtime,
            probe,
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
            ready_deadline=0.0,
        )
    assert runtime.remove_names == runtime.start_names


def test_run_qualification_surfaces_cleanup_failure(tmp_path: Path) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    runtime.remove_failures = 1
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match="container cleanup failed"):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
        )
    assert len(runtime.remove_names) == 2


@pytest.mark.parametrize(
    ("attribute", "value", "message"),
    [
        ("missing_returncode", 0, "started without a config file"),
        ("unreadable_check_returncode", 0, "accepted an unreadable config file"),
        ("missing_stdout", "leaked", "failure output leaked a credential"),
        ("missing_stderr", "leaked", "failure output leaked a credential"),
        ("unreadable_stdout", "leaked", "failure output leaked a credential"),
        ("unreadable_stderr", "leaked", "failure output leaked a credential"),
    ],
)
def test_run_qualification_fails_closed_for_missing_or_unreadable_config(
    tmp_path: Path, attribute: str, value: object, message: str
) -> None:
    raw = _raw_artifact(tmp_path)
    runtime = _FakeRuntime(raw_artifact=raw)
    if message == "failure output leaked a credential":
        setattr(runtime, attribute, f"error detail {SYNTHETIC_BOOTSTRAP_PASSWORD}")
    else:
        setattr(runtime, attribute, value)
    _calls, probe = _ready_probe_calls()
    with pytest.raises(QualificationError, match=message):
        run_qualification(
            runtime,
            probe,  # type: ignore[arg-type]
            image=runtime.image,
            version="0.9.0",
            platform="linux/amd64",
            raw_artifact=raw,
            revision="a" * 40,
            work_root=tmp_path / "work",
        )


def test_qualify_container_main_skips_cleanly_when_runtime_is_unavailable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: object
) -> None:
    monkeypatch.setattr(
        qualify_module,
        "runtime_unavailable_reason",
        lambda: "docker executable not found",
    )
    raw = tmp_path / "raw"
    raw.write_bytes(b"raw")
    output = tmp_path / "qualification.json"
    args = [
        "--image",
        "eggpool-ci:0.9.0-linux-amd64",
        "--version",
        "0.9.0",
        "--platform",
        "linux/amd64",
        "--raw-artifact",
        str(raw),
        "--output",
        str(output),
    ]
    code = qualify_main(args)
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert code == 0
    printed = json.loads(captured.out)
    assert printed == {
        "status": "skipped",
        "reason": "docker executable not found",
        "version": "0.9.0",
        "platform": "linux/amd64",
    }
    assert json.loads(output.read_text(encoding="utf-8")) == printed
    assert SYNTHETIC_BOOTSTRAP_PASSWORD not in captured.out
    assert SYNTHETIC_BOOTSTRAP_PASSWORD not in captured.err
    strict_output = tmp_path / "strict.json"
    code = qualify_main(
        [*args[:-2], "--output", str(strict_output), "--require-runtime"]
    )
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert code == 1
    assert (
        "container qualification failed: container runtime unavailable" in captured.err
    )
    assert "docker executable not found" in captured.err
    assert captured.out == ""
    assert not strict_output.exists()
    assert SYNTHETIC_BOOTSTRAP_PASSWORD not in captured.err


def test_workflow_container_jobs_are_tag_only_and_least_privilege() -> None:
    text = WORKFLOW.read_text(encoding="utf-8")
    summary = validate_workflow_text(text)
    assert summary["status"] == "pass"
    assert "build-container-linux-x86-64" in summary["jobs"]
    assert "build-container-linux-aarch64" in summary["jobs"]
    assert "publish-container-image" in summary["jobs"]
    assert summary["container_platforms"] == ["linux/amd64", "linux/arm64"]
    assert summary["container_base_digest"] == BASE_DIGEST
    blocks = job_blocks(text)
    for job in ("build-container-linux-x86-64", "build-container-linux-aarch64"):
        block = blocks[job]
        assert "prepare_container_context.py" in block
        assert "qualify_container_image.py" in block
        assert "--require-runtime" in block
        assert "release-release-bundle" in block
        assert "secrets." not in block
        assert "packages: write" not in block
        assert "docker push" not in block
        assert "docker login" not in block
        assert "maturin" not in block
        assert "cargo" not in block
    publish = blocks["publish-container-image"]
    assert "github.token" in publish
    assert "secrets." not in publish
    assert "docker push" not in publish
    assert "docker buildx build" not in publish
    assert "cargo" not in publish
    assert "maturin" not in publish
    assert "packages: write" in publish
    assert "contents: read" in publish


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (
            lambda text: text.replace(
                "  build-container-linux-aarch64:\n",
                "  build-container-linux-aarch64-removed:\n",
                1,
            ),
            "required jobs are missing",
        ),
        (
            lambda text: text.replace(
                "  build-container-linux-x86-64:\n"
                "    name: build linux amd64 container image\n"
                "    needs:\n"
                "      - validate-release\n"
                "      - aggregate-release-manifest\n",
                "  build-container-linux-x86-64:\n"
                "    name: build linux amd64 container image\n"
                "    needs:\n"
                "      - validate-release\n",
                1,
            ),
            "container build is not gated on the validated bundle",
        ),
        (
            lambda text: text.replace(
                "  build-container-linux-x86-64:\n"
                "    name: build linux amd64 container image\n"
                "    needs:\n"
                "      - validate-release\n"
                "      - aggregate-release-manifest\n"
                "    runs-on: ubuntu-latest\n"
                "    timeout-minutes: 30\n"
                "    permissions:\n"
                "      contents: read\n",
                "  build-container-linux-x86-64:\n"
                "    name: build linux amd64 container image\n"
                "    needs:\n"
                "      - validate-release\n"
                "      - aggregate-release-manifest\n"
                "    runs-on: ubuntu-latest\n"
                "    timeout-minutes: 30\n"
                "    permissions:\n"
                "      contents: read\n"
                "      packages: write\n",
                1,
            ),
            "over-privileged",
        ),
        (
            lambda text: text.replace(
                "      - uses: actions/download-artifact@"
                "d3f86a106a0bac45b974a628896c90dbdf5c8093\n"
                "        with:\n"
                "          name: release-release-bundle\n"
                "          path: dist/publish\n"
                "      - name: stage exact raw artifact into container context\n",
                "      - uses: actions/download-artifact@"
                "d3f86a106a0bac45b974a628896c90dbdf5c8093\n"
                "        with:\n"
                "          name: release-other\n"
                "          path: dist/publish\n"
                "      - name: stage exact raw artifact into container context\n",
                1,
            ),
            "validated release bundle",
        ),
        (
            lambda text: text.replace(
                "python scripts/prepare_container_context.py",
                "python scripts/other.py",
                1,
            ),
            "container context staging is missing",
        ),
        (
            lambda text: text.replace(
                "--output dist/container-context",
                "--output dist/other",
                1,
            ),
            "container context output is missing",
        ),
        (
            lambda text: text.replace(
                "--target-class linux-x86_64\n"
                "          --output dist/container-context",
                "--target-class linux-aarch64\n"
                "          --output dist/container-context",
                1,
            ),
            "container target class is missing",
        ),
        (
            lambda text: text.replace(
                "--manifest dist/publish/eggpool-${{ "
                "needs.validate-release.outputs.version"
                " }}-release-manifest.json",
                "--manifest dist/publish/manifest.json",
                1,
            ),
            "container context does not verify the release manifest",
        ),
        (
            lambda text: text.replace(
                "--raw-dir dist/publish/raw",
                "--raw-dir dist/raw",
                1,
            ),
            "does not consume validated raw artifacts",
        ),
        (
            lambda text: text.replace(
                "docker buildx build --platform linux/amd64 --load",
                "docker buildx build --platform linux/arm64 --load",
                1,
            ),
            "container native architecture build is missing",
        ),
        (
            lambda text: text.replace(
                'docker save --output dist/container-linux-amd64/image.tar "$image"',
                'docker save --output dist/container-linux-amd64/image.tar "$image"\n'
                '          docker push "$image"',
                1,
            ),
            "container build job must not publish",
        ),
        (
            lambda text: text.replace(
                'docker save --output dist/container-linux-amd64/image.tar "$image"',
                'docker save --output dist/container-linux-amd64/image.tar "$image"\n'
                "          cargo build --release",
                1,
            ),
            "container build job must not rebuild the binary",
        ),
        (
            lambda text: text.replace("          --require-runtime\n", "", 1),
            "container qualification must require a live runtime",
        ),
        (
            lambda text: text.replace(
                '            --version "$version" \\\n'
                "            --platform linux/amd64 \\\n"
                '            --raw-artifact "'
                'dist/publish/raw/eggpool-${version}-linux-x86_64" \\\n',
                '            --version "$version" \\\n'
                "            --platform linux/arm64 \\\n"
                '            --raw-artifact "'
                'dist/publish/raw/eggpool-${version}-linux-x86_64" \\\n',
                1,
            ),
            "container qualification platform is missing",
        ),
        (
            lambda text: text.replace(
                '--raw-artifact "dist/publish/raw/eggpool-${version}-linux-x86_64"',
                '--raw-artifact "dist/publish/raw/eggpool-${version}-linux-aarch64"',
                1,
            ),
            "container qualification does not consume the exact raw artifact",
        ),
        (
            lambda text: text.replace(
                '--revision "$GITHUB_SHA"',
                '--revision ""',
                1,
            ),
            "container qualification revision is missing",
        ),
        (
            lambda text: text.replace(
                "--output dist/container-linux-amd64/qualification.json",
                "--output /tmp/qualification.json",
                1,
            ),
            "container qualification output is missing",
        ),
        (
            lambda text: text.replace(
                'docker save --output dist/container-linux-amd64/image.tar "$image"',
                "docker image save --output "
                'dist/container-linux-amd64/image.tar "$image"',
                1,
            ),
            "container image archive export is missing",
        ),
        (
            lambda text: text.replace(
                "          name: container-linux-amd64\n"
                "          path: dist/container-linux-amd64\n"
                "          if-no-files-found: error",
                "          name: container-other\n"
                "          path: dist/container-linux-amd64\n"
                "          if-no-files-found: error",
                1,
            ),
            "container artifact upload name is missing",
        ),
        (
            lambda text: text.replace(
                "          name: container-linux-amd64\n"
                "          path: dist/container-linux-amd64\n"
                "          if-no-files-found: error",
                "          name: container-linux-amd64\n"
                "          path: dist/container-linux-amd64\n"
                "          if-no-files-found: warn",
                1,
            ),
            "container artifact upload must fail when empty",
        ),
        (
            lambda text: text.replace(
                "  build-wheel-macos-arm64:\n"
                "    name: build macOS arm64 wheel/raw pair\n"
                "    needs: validate-release\n"
                "    runs-on: macos-15\n"
                "    timeout-minutes: 45\n"
                "    permissions:\n"
                "      contents: read\n"
                "    steps:\n",
                "  build-wheel-macos-arm64:\n"
                "    name: build macOS arm64 wheel/raw pair\n"
                "    needs: validate-release\n"
                "    runs-on: macos-15\n"
                "    timeout-minutes: 45\n"
                "    permissions:\n"
                "      contents: read\n"
                "    steps:\n"
                "      - run: docker build .\n",
                1,
            ),
            "container build or publication appears in a forbidden job",
        ),
        (
            lambda text: text.replace(
                "github.event_name == 'push' && "
                "github.repository == 'eggstack/eggpool'",
                "github.repository == 'eggstack/eggpool'",
                1,
            ),
            "container publication must be tag-push only",
        ),
        (
            lambda text: text.replace(
                " && github.repository == 'eggstack/eggpool'",
                "",
                1,
            ),
            "container publication repository is not fixed",
        ),
        (
            lambda text: text.replace(
                " && github.ref == format('refs/tags/v{0}', "
                "needs.validate-release.outputs.version)",
                "",
                1,
            ),
            "container publication version/tag gate is missing",
        ),
        (
            lambda text: text.replace("      - build-container-linux-aarch64\n", "", 1),
            "container publication is missing dependency",
        ),
        (
            lambda text: text.replace(
                "    permissions:\n"
                "      contents: read\n"
                "      packages: write\n"
                "    steps:\n",
                "    permissions:\n      contents: read\n    steps:\n",
                1,
            ),
            "container publication permissions must be contents read and "
            "packages write",
        ),
        (
            lambda text: text.replace(
                "    permissions:\n"
                "      contents: read\n"
                "      packages: write\n"
                "    steps:\n",
                "    permissions:\n"
                "      contents: read\n"
                "      packages: write\n"
                "      actions: write\n"
                "    steps:\n",
                1,
            ),
            "only the scoped packages write permission",
        ),
        (
            lambda text: text.replace(
                "      - uses: actions/download-artifact@"
                "d3f86a106a0bac45b974a628896c90dbdf5c8093\n"
                "        with:\n"
                "          name: container-linux-arm64\n"
                "          path: dist/container-linux-arm64\n"
                "      - name: publish exact multi-architecture container image\n",
                "      - uses: actions/download-artifact@"
                "d3f86a106a0bac45b974a628896c90dbdf5c8093\n"
                "        with:\n"
                "          name: container-other\n"
                "          path: dist/container-linux-arm64\n"
                "      - name: publish exact multi-architecture container image\n",
                1,
            ),
            "container publication is missing artifact: container-linux-arm64",
        ),
        (
            lambda text: text.replace(
                "python scripts/publish_container_image.py",
                "python scripts/other.py",
                1,
            ),
            "container publication script is missing",
        ),
        (
            lambda text: text.replace(
                '            --version "${{ needs.validate-release.outputs.version }}"',
                '            --version "${{ github.sha }}"',
                1,
            ),
            "container publication version is not derived",
        ),
        (
            lambda text: text.replace(
                '            --manifest "dist/publish/eggpool-${{ '
                "needs.validate-release.outputs.version"
                ' }}-release-manifest.json"',
                '            --manifest "dist/publish/release-manifest.json"',
                1,
            ),
            "container publication manifest is not the derived release manifest",
        ),
        (
            lambda text: text.replace(
                "--container-linux-arm64 dist/container-linux-arm64",
                "--container-linux-arm64 dist/container-linux-amd64",
                1,
            ),
            "container publication is missing the arm64 image artifact",
        ),
        (
            lambda text: text.replace(
                "--registry ghcr.io",
                "--registry registry.example",
                1,
            ),
            "container publication registry is not fixed",
        ),
        (
            lambda text: text.replace(
                "--repository eggstack/eggpool",
                "--repository other/repo",
                1,
            ),
            "container publication repository argument is missing",
        ),
        (
            lambda text: text.replace(
                "--output dist/container-publish-result.json",
                "--output /tmp/container-publish-result.json",
                1,
            ),
            "container publication result output is missing",
        ),
        (
            lambda text: text.replace(
                "          printf '%s' \"$GHCR_TOKEN\" | docker login ghcr.io "
                '--username "${{ github.actor }}" --password-stdin\n',
                "          printf '%s' \"$GHCR_TOKEN\" | docker login ghcr.io "
                '--username "${{ github.actor }}" --password-stdin\n'
                "          docker build .\n",
                1,
            ),
            "container publication must not rebuild the proxy or container",
        ),
        (
            lambda text: text.replace(
                "      - name: publish exact multi-architecture container image\n",
                "      - name: publish exact multi-architecture container image "
                "workflow_dispatch\n",
                1,
            ),
            "manual dispatch must not publish a container image",
        ),
        (
            lambda text: text + "\n# :latest\n",
            "moving latest tag",
        ),
        (
            lambda text: text + "\n# --platform linux/riscv64\n",
            "container platform set disagrees",
        ),
    ],
)
def test_workflow_rejects_container_contract_mutations(
    mutation: object, message: str
) -> None:
    text = WORKFLOW.read_text(encoding="utf-8")
    mutated = mutation(text)  # type: ignore[operator]
    assert mutated != text
    with pytest.raises(WorkflowValidationError, match=message):
        validate_workflow_text(mutated)


def _raw_sha(platform: str) -> str:
    return "1" * 64 if platform == "linux/amd64" else "2" * 64


def _image_id(platform: str) -> str:
    return "sha256:" + ("a" * 64 if platform == "linux/amd64" else "b" * 64)


def _manifest() -> dict[str, object]:
    return {
        "release_version": "0.9.0",
        "source_commit": "a" * 40,
        "artifacts": [
            {
                "kind": "eggpool",
                "product_target": "linux-x86_64",
                "raw": {
                    "filename": "eggpool-0.9.0-linux-x86_64",
                    "sha256": _raw_sha("linux/amd64"),
                },
                "qualification": {"result": "pass"},
            },
            {
                "kind": "eggpool",
                "product_target": "linux-aarch64",
                "raw": {
                    "filename": "eggpool-0.9.0-linux-aarch64",
                    "sha256": _raw_sha("linux/arm64"),
                },
                "qualification": {"result": "pass"},
            },
        ],
    }


def _qualification(
    *,
    platform: str = "linux/amd64",
    version: str = "0.9.0",
    revision: str = "a" * 40,
    raw_sha: str | None = None,
    image_id: str | None = None,
) -> dict[str, object]:
    return {
        "status": "pass",
        "image": local_image_reference(version, platform),
        "image_id": _image_id(platform) if image_id is None else image_id,
        "version": version,
        "revision": revision,
        "platform": platform,
        "raw_sha256": _raw_sha(platform) if raw_sha is None else raw_sha,
        "executable_sha256": _raw_sha(platform) if raw_sha is None else raw_sha,
        "uid": "65532",
        "gid": "65532",
        "checks": {
            "image_config": "pass",
            "non_root_user": "pass",
            "executable_digest": "pass",
        },
    }


def _loaded_image(
    platform: str = "linux/amd64",
    *,
    version: str = "0.9.0",
    revision: str = "a" * 40,
) -> dict[str, object]:
    return {
        "Id": _image_id(platform),
        "Os": "linux",
        "Architecture": "amd64" if platform == "linux/amd64" else "arm64",
        "Config": {
            "Labels": {
                "org.opencontainers.image.version": version,
                "org.opencontainers.image.revision": revision,
            },
            "Entrypoint": ["/usr/local/bin/eggpool"],
            "Cmd": ["serve", "--verbose"],
            "User": "65532:65532",
        },
    }


def _write_publish_fixture(
    tmp_path: Path, *, version: str = "0.9.0"
) -> dict[str, object]:
    manifest_data = _manifest()
    manifest_path = tmp_path / "release-manifest.json"
    manifest_path.write_text(json.dumps(manifest_data), encoding="utf-8")
    archive_directories: dict[str, Path] = {}
    for platform in ("linux/amd64", "linux/arm64"):
        directory = tmp_path / f"container-{platform.replace('/', '-')}"
        directory.mkdir(exist_ok=True)
        (directory / "qualification.json").write_text(
            json.dumps(_qualification(platform=platform)), encoding="utf-8"
        )
        (directory / "image.tar").write_bytes(b"image-archive")
        archive_directories[platform] = directory
    return {
        "manifest": manifest_data,
        "manifest_path": manifest_path,
        "archive_directories": archive_directories,
    }


class _FakePublisher:
    def __init__(
        self,
        inspections: dict[str, dict[str, object]],
        digests: dict[str, str],
        *,
        existing: set[str] | None = None,
        index_digest: str | None = None,
        index_platforms: set[str] | None = None,
        fail_on: set[str] | None = None,
    ) -> None:
        self.inspections = inspections
        self.digests = digests
        self.existing = set(existing or set())
        self.index_digest = (
            "sha256:" + "d" * 64 if index_digest is None else index_digest
        )
        self.index_platforms = (
            {"linux/amd64", "linux/arm64"}
            if index_platforms is None
            else set(index_platforms)
        )
        self.fail_on = set(fail_on or set())
        self.calls: list[tuple[object, ...]] = []

    def _maybe_fail(self, name: str) -> None:
        if name in self.fail_on:
            raise PublicationError(f"{name} failed")

    def load_archive(self, archive: Path) -> None:
        self.calls.append(("load_archive", str(archive)))
        self._maybe_fail("load_archive")

    def inspect_image(self, reference: str) -> dict[str, object]:
        self.calls.append(("inspect_image", reference))
        self._maybe_fail("inspect_image")
        return self.inspections[reference]

    def manifest_exists(self, reference: str) -> bool:
        self.calls.append(("manifest_exists", reference))
        self._maybe_fail("manifest_exists")
        return reference in self.existing

    def push_image(self, local_reference: str, remote_reference: str) -> None:
        self.calls.append(("push_image", local_reference, remote_reference))
        self._maybe_fail("push_image")

    def remote_digest(self, reference: str) -> str:
        self.calls.append(("remote_digest", reference))
        self._maybe_fail("remote_digest")
        return self.digests[reference]

    def create_index(self, reference: str, members: object) -> None:
        self.calls.append(("create_index", reference, tuple(members)))  # type: ignore[arg-type]
        self._maybe_fail("create_index")

    def inspect_index(self, reference: str) -> tuple[str, set[str]]:
        self.calls.append(("inspect_index", reference))
        self._maybe_fail("inspect_index")
        return self.index_digest, set(self.index_platforms)


def _publisher_for(
    fixture: dict[str, object],
    *,
    existing: set[str] | None = None,
    index_digest: str | None = None,
    index_platforms: set[str] | None = None,
    fail_on: set[str] | None = None,
    digests: dict[str, str] | None = None,
) -> _FakePublisher:
    references = image_references("ghcr.io", "eggstack/eggpool", "0.9.0")
    platforms = references["platforms"]
    assert isinstance(platforms, dict)
    inspections = {
        local_image_reference("0.9.0", platform): _loaded_image(platform)
        for platform in ("linux/amd64", "linux/arm64")
    }
    remote_digests = (
        {
            platforms["linux/amd64"]: "sha256:" + "9" * 64,
            platforms["linux/arm64"]: "sha256:" + "8" * 64,
        }
        if digests is None
        else digests
    )
    return _FakePublisher(
        inspections,
        remote_digests,
        existing=existing,
        index_digest=index_digest,
        index_platforms=index_platforms,
        fail_on=fail_on,
    )


def test_image_references_are_exact_and_never_latest() -> None:
    assert image_references("ghcr.io", "eggstack/eggpool", "0.9.0") == {
        "base": "ghcr.io/eggstack/eggpool",
        "version": "ghcr.io/eggstack/eggpool:0.9.0",
        "platforms": {
            "linux/amd64": "ghcr.io/eggstack/eggpool:0.9.0-linux-amd64",
            "linux/arm64": "ghcr.io/eggstack/eggpool:0.9.0-linux-arm64",
        },
    }
    assert (
        local_image_reference("0.9.0", "linux/amd64") == "eggpool-ci:0.9.0-linux-amd64"
    )
    assert (
        local_image_reference("0.9.0", "linux/arm64") == "eggpool-ci:0.9.0-linux-arm64"
    )
    for version in ("", "v0.9.0", "0.9", "0.9.0.1", "latest"):
        with pytest.raises(PublicationError, match="version is malformed"):
            image_references("ghcr.io", "eggstack/eggpool", version)
        with pytest.raises(PublicationError, match="version is malformed"):
            local_image_reference(version, "linux/amd64")
    for registry in ("", "ghcr.io/path", "ghcr.io:443"):
        with pytest.raises(PublicationError, match="registry is malformed"):
            image_references(registry, "eggstack/eggpool", "0.9.0")
    for repository in ("", "/repo", "repo/"):
        with pytest.raises(PublicationError, match="repository is malformed"):
            image_references("ghcr.io", repository, "0.9.0")
    with pytest.raises(PublicationError, match="platform is not supported"):
        local_image_reference("0.9.0", "linux/riscv64")


def test_load_manifest_requires_exact_release_identity(tmp_path: Path) -> None:
    path = tmp_path / "manifest.json"
    manifest = _manifest()
    path.write_text(json.dumps(manifest), encoding="utf-8")
    assert load_manifest(path, version="0.9.0") == manifest
    with pytest.raises(PublicationError, match="version disagrees"):
        load_manifest(path, version="0.8.3")
    for commit in ("", "a" * 39, "G" * 40, 7):
        changed = copy.deepcopy(manifest)
        changed["source_commit"] = commit
        path.write_text(json.dumps(changed), encoding="utf-8")
        with pytest.raises(PublicationError, match="source commit is malformed"):
            load_manifest(path, version="0.9.0")
    changed = copy.deepcopy(manifest)
    changed["artifacts"] = "bad"
    path.write_text(json.dumps(changed), encoding="utf-8")
    with pytest.raises(PublicationError, match="no artifact list"):
        load_manifest(path, version="0.9.0")
    with pytest.raises(PublicationError, match="could not be read"):
        load_manifest(tmp_path / "missing.json", version="0.9.0")
    invalid = tmp_path / "invalid.json"
    invalid.write_text("not json", encoding="utf-8")
    with pytest.raises(PublicationError, match="could not be read"):
        load_manifest(invalid, version="0.9.0")
    array = tmp_path / "array.json"
    array.write_text("[]", encoding="utf-8")
    with pytest.raises(PublicationError, match="not a JSON object"):
        load_manifest(array, version="0.9.0")


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (
            lambda manifest: manifest["artifacts"][0]["raw"].update(
                {"filename": "wrong-name"}
            ),
            "raw artifact filename disagrees",
        ),
        (
            lambda manifest: manifest["artifacts"][0]["raw"].update(
                {"sha256": "short"}
            ),
            "raw artifact digest is malformed",
        ),
        (
            lambda manifest: manifest["artifacts"][0].update(
                {"qualification": {"result": "fail"}}
            ),
            "qualification did not pass",
        ),
        (
            lambda manifest: manifest["artifacts"][0].pop("qualification"),
            "qualification did not pass",
        ),
        (
            lambda manifest: manifest["artifacts"][0].pop("raw"),
            "raw artifact is missing",
        ),
        (
            lambda manifest: manifest["artifacts"][0].update(
                {"product_target": "macos-arm64"}
            ),
            "must contain one artifact",
        ),
        (
            lambda manifest: manifest["artifacts"].append(
                copy.deepcopy(manifest["artifacts"][0])
            ),
            "must contain one artifact",
        ),
        (
            lambda manifest: manifest.update({"artifacts": "bad"}),
            "no artifact list",
        ),
    ],
)
def test_manifest_artifact_rejects_invalid_entries(
    mutation: object, message: str
) -> None:
    manifest = _manifest()
    mutation(manifest)  # type: ignore[operator]
    with pytest.raises(PublicationError, match=message):
        _manifest_artifact(manifest, version="0.9.0", target_class="linux-x86_64")


def test_load_qualification_validates_every_field(tmp_path: Path) -> None:
    manifest = _manifest()
    path = tmp_path / "qualification.json"
    valid = _qualification()
    path.write_text(json.dumps(valid), encoding="utf-8")
    assert (
        load_qualification(
            path, version="0.9.0", platform="linux/amd64", manifest=manifest
        )
        == valid
    )
    with pytest.raises(PublicationError, match="platform is not supported"):
        load_qualification(
            path, version="0.9.0", platform="linux/riscv64", manifest=manifest
        )
    with pytest.raises(PublicationError, match="could not be read"):
        load_qualification(
            tmp_path / "missing.json",
            version="0.9.0",
            platform="linux/amd64",
            manifest=manifest,
        )


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (lambda value: value.update({"status": "failed"}), "did not pass"),
        (lambda value: value.update({"version": "0.8.3"}), "version disagrees"),
        (lambda value: value.update({"platform": "linux/arm64"}), "platform disagrees"),
        (lambda value: value.update({"raw_sha256": "0" * 64}), "raw digest disagrees"),
        (
            lambda value: value.update({"executable_sha256": "0" * 64}),
            "executable digest disagrees",
        ),
        (lambda value: value.update({"revision": "b" * 40}), "revision disagrees"),
        (
            lambda value: value.update({"image_id": "sha256:short"}),
            "identity is malformed",
        ),
        (lambda value: value.update({"checks": {}}), "checks are missing"),
        (
            lambda value: value["checks"].update({"image_config": "pending"}),
            "checks did not pass",
        ),
        (lambda value: value.update({"uid": "0"}), "user is not the fixed identity"),
        (lambda value: value.update({"gid": "0"}), "user is not the fixed identity"),
    ],
)
def test_load_qualification_rejects_mutations(
    tmp_path: Path, mutation: object, message: str
) -> None:
    qualification = _qualification()
    mutation(qualification)  # type: ignore[operator]
    path = tmp_path / "qualification.json"
    path.write_text(json.dumps(qualification), encoding="utf-8")
    with pytest.raises(PublicationError, match=message):
        load_qualification(
            path,
            version="0.9.0",
            platform="linux/amd64",
            manifest=_manifest(),
        )


def test_verify_loaded_image_accepts_both_user_spellings() -> None:
    qualification = _qualification()
    _verify_loaded_image(
        _loaded_image(),
        platform="linux/amd64",
        qualification=qualification,
        version="0.9.0",
        source_commit="a" * 40,
    )
    numeric = _loaded_image()
    numeric["Config"]["User"] = "65532"  # type: ignore[index]
    _verify_loaded_image(
        numeric,
        platform="linux/amd64",
        qualification=qualification,
        version="0.9.0",
        source_commit="a" * 40,
    )


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (
            lambda value: value.update({"Id": "sha256:" + "f" * 64}),
            "identity disagrees",
        ),
        (lambda value: value.update({"Os": "windows"}), "OS is not Linux"),
        (
            lambda value: value.update({"Architecture": "arm64"}),
            "architecture disagrees",
        ),
        (lambda value: value.pop("Config"), "config is missing"),
        (
            lambda value: value["Config"].pop("Labels"),
            "labels are missing",
        ),
        (
            lambda value: value["Config"]["Labels"].update(
                {"org.opencontainers.image.version": "0.8.3"}
            ),
            "version label disagrees",
        ),
        (
            lambda value: value["Config"]["Labels"].update(
                {"org.opencontainers.image.revision": "b" * 40}
            ),
            "revision label disagrees",
        ),
        (
            lambda value: value["Config"].update({"Entrypoint": ["/bin/sh"]}),
            "entrypoint disagrees",
        ),
        (
            lambda value: value["Config"].update({"Cmd": ["serve"]}),
            "default command disagrees",
        ),
        (
            lambda value: value["Config"].update({"User": "0:0"}),
            "user is not the fixed non-root identity",
        ),
    ],
)
def test_verify_loaded_image_rejects_mutations(mutation: object, message: str) -> None:
    inspection = _loaded_image()
    mutation(inspection)  # type: ignore[operator]
    with pytest.raises(PublicationError, match=message):
        _verify_loaded_image(
            inspection,
            platform="linux/amd64",
            qualification=_qualification(),
            version="0.9.0",
            source_commit="a" * 40,
        )


def test_validate_index_inspection_requires_exact_digest_and_platforms() -> None:
    validate_index_inspection("sha256:" + "d" * 64, {"linux/amd64", "linux/arm64"})
    with pytest.raises(PublicationError, match="digest is malformed"):
        validate_index_inspection("sha256:short", {"linux/amd64", "linux/arm64"})
    with pytest.raises(PublicationError, match="platforms disagree"):
        validate_index_inspection("sha256:" + "d" * 64, {"linux/amd64"})
    with pytest.raises(PublicationError, match="platforms disagree"):
        validate_index_inspection(
            "sha256:" + "d" * 64,
            {"linux/amd64", "linux/arm64", "linux/riscv64"},
        )


def test_publish_images_pushes_arch_tags_before_creating_exact_index(
    tmp_path: Path,
) -> None:
    fixture = _write_publish_fixture(tmp_path)
    manifest_path = fixture["manifest_path"]
    archive_directories = fixture["archive_directories"]
    assert isinstance(manifest_path, Path)
    assert isinstance(archive_directories, dict)
    publisher = _publisher_for(fixture)
    result = publish_images(
        publisher,
        version="0.9.0",
        manifest_path=manifest_path,
        archive_directories=archive_directories,
        registry="ghcr.io",
        repository="eggstack/eggpool",
    )
    assert result == {
        "status": "pass",
        "version": "0.9.0",
        "source_commit": "a" * 40,
        "registry": "ghcr.io",
        "repository": "eggstack/eggpool",
        "tag": "ghcr.io/eggstack/eggpool:0.9.0",
        "digest": "sha256:" + "d" * 64,
        "platforms": {
            "linux/amd64": {
                "tag": "ghcr.io/eggstack/eggpool:0.9.0-linux-amd64",
                "digest": "sha256:" + "9" * 64,
                "image_id": _image_id("linux/amd64"),
            },
            "linux/arm64": {
                "tag": "ghcr.io/eggstack/eggpool:0.9.0-linux-arm64",
                "digest": "sha256:" + "8" * 64,
                "image_id": _image_id("linux/arm64"),
            },
        },
    }
    assert "latest" not in json.dumps(result)
    assert [call[0] for call in publisher.calls] == [
        "load_archive",
        "inspect_image",
        "load_archive",
        "inspect_image",
        "manifest_exists",
        "manifest_exists",
        "manifest_exists",
        "push_image",
        "remote_digest",
        "push_image",
        "remote_digest",
        "create_index",
        "inspect_index",
    ]
    assert publisher.calls[4:] == [
        ("manifest_exists", "ghcr.io/eggstack/eggpool:0.9.0"),
        ("manifest_exists", "ghcr.io/eggstack/eggpool:0.9.0-linux-amd64"),
        ("manifest_exists", "ghcr.io/eggstack/eggpool:0.9.0-linux-arm64"),
        (
            "push_image",
            "eggpool-ci:0.9.0-linux-amd64",
            "ghcr.io/eggstack/eggpool:0.9.0-linux-amd64",
        ),
        ("remote_digest", "ghcr.io/eggstack/eggpool:0.9.0-linux-amd64"),
        (
            "push_image",
            "eggpool-ci:0.9.0-linux-arm64",
            "ghcr.io/eggstack/eggpool:0.9.0-linux-arm64",
        ),
        ("remote_digest", "ghcr.io/eggstack/eggpool:0.9.0-linux-arm64"),
        (
            "create_index",
            "ghcr.io/eggstack/eggpool:0.9.0",
            (
                "ghcr.io/eggstack/eggpool:0.9.0-linux-amd64",
                "ghcr.io/eggstack/eggpool:0.9.0-linux-arm64",
            ),
        ),
        ("inspect_index", "ghcr.io/eggstack/eggpool:0.9.0"),
    ]


def test_publish_images_requires_exact_platform_set(tmp_path: Path) -> None:
    fixture = _write_publish_fixture(tmp_path)
    manifest_path = fixture["manifest_path"]
    archive_directories = fixture["archive_directories"]
    assert isinstance(manifest_path, Path)
    assert isinstance(archive_directories, dict)
    publisher = _publisher_for(fixture)
    with pytest.raises(PublicationError, match="exactly the two supported"):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories={"linux/amd64": archive_directories["linux/amd64"]},
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    with pytest.raises(PublicationError, match="exactly the two supported"):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories={
                **archive_directories,
                "linux/riscv64": archive_directories["linux/amd64"],
            },
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    assert publisher.calls == []


@pytest.mark.parametrize("existing_key", ["version", "linux/amd64", "linux/arm64"])
def test_publish_images_refuses_existing_tags_before_any_push(
    tmp_path: Path, existing_key: str
) -> None:
    fixture = _write_publish_fixture(tmp_path)
    references = image_references("ghcr.io", "eggstack/eggpool", "0.9.0")
    platforms = references["platforms"]
    assert isinstance(platforms, dict)
    existing = {
        "version": references["version"],
        "linux/amd64": platforms["linux/amd64"],
        "linux/arm64": platforms["linux/arm64"],
    }[existing_key]
    publisher = _publisher_for(fixture, existing={str(existing)})
    manifest_path = fixture["manifest_path"]
    archive_directories = fixture["archive_directories"]
    assert isinstance(manifest_path, Path)
    assert isinstance(archive_directories, dict)
    with pytest.raises(
        PublicationError, match="tag already exists; refusing to overwrite"
    ):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    assert not any(
        call[0] in ("push_image", "create_index") for call in publisher.calls
    )


def test_publish_images_fails_closed_on_archive_and_qualification_errors(
    tmp_path: Path,
) -> None:
    fixture = _write_publish_fixture(tmp_path)
    manifest_path = fixture["manifest_path"]
    archive_directories = fixture["archive_directories"]
    assert isinstance(manifest_path, Path)
    assert isinstance(archive_directories, dict)
    amd64 = archive_directories["linux/amd64"]
    assert isinstance(amd64, Path)
    publisher = _publisher_for(fixture)
    qualification_path = amd64 / "qualification.json"
    original_qualification = qualification_path.read_text(encoding="utf-8")
    qualification_path.unlink()
    with pytest.raises(
        PublicationError, match="qualification result could not be read"
    ):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    qualification_path.write_text(original_qualification, encoding="utf-8")
    image_path = amd64 / "image.tar"
    original_image = image_path.read_bytes()
    image_path.write_bytes(b"")
    with pytest.raises(PublicationError, match="container image archive is missing"):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    image_path.unlink()
    with pytest.raises(PublicationError, match="container image archive is missing"):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    image_path.write_bytes(original_image)
    for method in (
        "load_archive",
        "inspect_image",
        "manifest_exists",
        "push_image",
        "create_index",
    ):
        failing = _publisher_for(fixture, fail_on={method})
        with pytest.raises(PublicationError, match=f"{method} failed"):
            publish_images(
                failing,
                version="0.9.0",
                manifest_path=manifest_path,
                archive_directories=archive_directories,
                registry="ghcr.io",
                repository="eggstack/eggpool",
            )


def test_publish_images_rejects_bad_remote_digests_and_index_inspection(
    tmp_path: Path,
) -> None:
    fixture = _write_publish_fixture(tmp_path)
    manifest_path = fixture["manifest_path"]
    archive_directories = fixture["archive_directories"]
    assert isinstance(manifest_path, Path)
    assert isinstance(archive_directories, dict)
    references = image_references("ghcr.io", "eggstack/eggpool", "0.9.0")
    platforms = references["platforms"]
    assert isinstance(platforms, dict)
    bad_digests = {
        platforms["linux/amd64"]: "not-a-digest",
        platforms["linux/arm64"]: "sha256:" + "8" * 64,
    }
    publisher = _publisher_for(fixture, digests=bad_digests)  # type: ignore[arg-type]
    with pytest.raises(
        PublicationError, match="pushed container image digest is malformed"
    ):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    assert not any(call[0] == "create_index" for call in publisher.calls)
    bad_index_digest = _publisher_for(fixture, index_digest="sha256:short")
    with pytest.raises(PublicationError, match="index digest is malformed"):
        publish_images(
            bad_index_digest,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )
    missing_platform = _publisher_for(fixture, index_platforms={"linux/amd64"})
    with pytest.raises(PublicationError, match="index platforms disagree"):
        publish_images(
            missing_platform,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )


def test_publish_images_propagates_loaded_image_mismatch(tmp_path: Path) -> None:
    fixture = _write_publish_fixture(tmp_path)
    manifest_path = fixture["manifest_path"]
    archive_directories = fixture["archive_directories"]
    assert isinstance(manifest_path, Path)
    assert isinstance(archive_directories, dict)
    publisher = _publisher_for(fixture)
    local_reference = local_image_reference("0.9.0", "linux/amd64")
    publisher.inspections[local_reference]["Config"]["User"] = "0:0"  # type: ignore[index]
    with pytest.raises(
        PublicationError, match="user is not the fixed non-root identity"
    ):
        publish_images(
            publisher,
            version="0.9.0",
            manifest_path=manifest_path,
            archive_directories=archive_directories,
            registry="ghcr.io",
            repository="eggstack/eggpool",
        )


def test_publish_container_main_requires_runtime_and_emits_result(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: object
) -> None:
    fixture = _write_publish_fixture(tmp_path)
    manifest_path = fixture["manifest_path"]
    archive_directories = fixture["archive_directories"]
    assert isinstance(manifest_path, Path)
    assert isinstance(archive_directories, dict)
    output = tmp_path / "publish-result.json"
    args = [
        "--version",
        "0.9.0",
        "--manifest",
        str(manifest_path),
        "--container-linux-amd64",
        str(archive_directories["linux/amd64"]),
        "--container-linux-arm64",
        str(archive_directories["linux/arm64"]),
        "--registry",
        "ghcr.io",
        "--repository",
        "eggstack/eggpool",
        "--output",
        str(output),
    ]
    monkeypatch.setattr(publish_module.shutil, "which", lambda _name: None)
    code = publish_main(args)
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert code == 1
    assert "container publication failed: container runtime unavailable" in captured.err
    assert captured.out == ""
    assert not output.exists()
    publisher = _publisher_for(fixture)
    monkeypatch.setattr(publish_module.shutil, "which", lambda _name: "docker")
    monkeypatch.setattr(
        publish_module,
        "DockerPublisher",
        lambda _executable: publisher,
    )
    code = publish_main(args)
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert code == 0
    result = json.loads(captured.out)
    assert result["status"] == "pass"
    assert result["tag"] == "ghcr.io/eggstack/eggpool:0.9.0"
    assert json.loads(output.read_text(encoding="utf-8")) == result
    assert captured.err == ""
    existing_output = tmp_path / "existing-result.json"
    failing = _publisher_for(fixture, existing={"ghcr.io/eggstack/eggpool:0.9.0"})
    monkeypatch.setattr(
        publish_module,
        "DockerPublisher",
        lambda _executable: failing,
    )
    code = publish_main([*args[:-2], "--output", str(existing_output)])
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert code == 1
    assert "tag already exists; refusing to overwrite" in captured.err
    assert not existing_output.exists()
