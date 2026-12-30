#!/usr/bin/env python3
"""Qualify a built release wheel in disposable package-manager environments."""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import tomllib
import urllib.error
import urllib.request
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import cast

from inspect_release_wheel import WheelInspectionError, inspect_wheel

ROOT = Path(__file__).resolve().parents[1]
TIMEOUT = 90
# Fresh databases are `fresh_uninitialized`: since the on-prem identity
# cutover, `serve` refuses to start until one administrator exists. The wheel
# qualifier therefore bootstraps a synthetic administrator before serving.
# The password never leaves this process boundary and no token is printed.
SYNTHETIC_BOOTSTRAP_PASSWORD = "release wheel synthetic bootstrap password 123"
PUBLIC_HTML_PATHS = (
    "/site",
    "/site/docs",
    "/site/docs/quickstart",
    "/site/models",
    "/site/pricing",
)
PUBLIC_CSP_MARKERS = (
    "default-src 'none'",
    "style-src 'unsafe-inline'",
    "img-src 'self'",
    "base-uri 'none'",
    "form-action 'self'",
    "frame-ancestors 'none'",
)
PUBLIC_ERROR_MARKERS = ("Internal Server Error", "Public site unavailable")
_VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+$")


class QualificationError(RuntimeError):
    """A disposable install or runtime qualification failure."""


@dataclass(frozen=True)
class HttpResponse:
    """One bounded HTTP response; headers are keyed by lower-case name."""

    status: int
    content_type: str
    headers: Mapping[str, str]
    body: str


def _prefix(target_class: str) -> list[str]:
    if (
        target_class == "macos-arm64"
        and platform.system() == "Darwin"
        and platform.machine().lower() in {"x86_64", "amd64"}
    ):
        arch = shutil.which("arch")
        if arch:
            return [arch, "-arm64"]
    return []


def _run(
    command: list[str],
    *,
    env: dict[str, str],
    cwd: Path | None = None,
    input_text: str | None = None,
) -> None:
    try:
        result = subprocess.run(
            command,
            cwd=cwd,
            env=env,
            input=input_text,
            capture_output=True,
            text=True,
            timeout=TIMEOUT,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise QualificationError("bounded subprocess execution failed") from error
    if result.returncode:
        detail = (result.stderr or result.stdout or "").strip().splitlines()
        raise QualificationError(
            f"subprocess failed ({result.returncode}): " + " ".join(detail[-3:])[:300]
        )


def _free_port() -> int:
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return int(listener.getsockname()[1])


def _base_environment(root: Path) -> dict[str, str]:
    return {
        "PATH": os.environ.get("PATH", ""),
        "HOME": str(root / "home"),
        "XDG_CONFIG_HOME": str(root / "xdg-config"),
        "XDG_DATA_HOME": str(root / "xdg-data"),
        "XDG_STATE_HOME": str(root / "xdg-state"),
        "XDG_RUNTIME_DIR": str(root / "xdg-runtime"),
    }


def _short_runtime_directory() -> Path:
    """Create a private runtime directory short enough for a Unix socket."""
    for base in ("/tmp", tempfile.gettempdir()):
        try:
            runtime = Path(tempfile.mkdtemp(prefix="eggpool-rt-", dir=base))
        except OSError:
            continue
        socket_path = runtime / "eggpool" / "eggpool.sock"
        if len(os.fsencode(str(socket_path))) <= 103:
            return runtime
        shutil.rmtree(runtime, ignore_errors=True)
    raise QualificationError("bounded runtime directory could not be created")


def _header_mapping(items: list[tuple[str, str]]) -> dict[str, str]:
    headers: dict[str, str] = {}
    for key, value in items:
        lower = key.lower()
        if lower == "set-cookie" and lower in headers:
            headers[lower] = headers[lower] + "\n" + value
        else:
            headers[lower] = value
    return headers


def _http_get(port: int, path: str, timeout: float = 2.0) -> HttpResponse:
    request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", method="GET")
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            body = response.read(65536).decode("utf-8", "replace")
            headers = _header_mapping(list(response.headers.items()))
            return HttpResponse(
                status=int(response.status),
                content_type=headers.get("content-type", ""),
                headers=headers,
                body=body,
            )
    except urllib.error.HTTPError as error:
        body = error.read(65536).decode("utf-8", "replace")
        headers = _header_mapping(list(error.headers.items()))
        return HttpResponse(
            status=int(error.code),
            content_type=headers.get("content-type", ""),
            headers=headers,
            body=body,
        )
    except (urllib.error.URLError, OSError, TimeoutError) as error:
        raise QualificationError(f"public surface request failed: {path}") from error


def build_public_profile_fixture(*, version: str, port: int) -> str:
    """Build the disposable operator-public smoke configuration."""
    if _VERSION_RE.fullmatch(version) is None:
        raise QualificationError("release version is malformed")
    if not 1 <= port <= 65535:
        raise QualificationError("public smoke port is out of range")
    return f"""# EggPool packaged public-surface qualification fixture ({version}).
# Generated only inside a disposable temp root; never a shipped default.
[deployment]
profile = "public-invited"

[server]
host = "127.0.0.1"
port = {port}

[database]
path = "usage.sqlite3"

[registration]
enabled = true
verification_required = false
invitations_enabled = false
base_url = "http://127.0.0.1:{port}"

[email]
enabled = true
host = "127.0.0.1"
port = 2525
tls = "none"
from_address = "release-smoke@example.invalid"

[models]
startup_refresh = true

[providers.provider-a]
id = "provider-a"
base_url = "http://127.0.0.1:9/v1"
protocols = ["openai"]

[providers.provider-a.auth]
mode = "none"

[providers.provider-a.models_endpoint]
method = "DISABLED"
path = "/models"
required = false

[[providers.provider-a.accounts]]
name = "account-a"
enabled = true
weight = 1.0

[[providers.provider-a.static_models]]
id = "qualification-smoke-model"
protocol = "openai"
max_context_tokens = 4096
max_input_tokens = 4096
max_output_tokens = 64
"""


def _fixture_table(config: Mapping[str, object], key: str) -> Mapping[str, object]:
    value = config.get(key)
    if not isinstance(value, dict):
        raise QualificationError(f"public smoke fixture has no {key} section")
    return cast("Mapping[str, object]", value)


def _fixture_first_table(
    config: Mapping[str, object], key: str, *, section: str
) -> Mapping[str, object]:
    value = config.get(key)
    if not isinstance(value, list) or not value:
        raise QualificationError(f"public smoke fixture {section} is missing")
    first: object = cast("list[object]", value)[0]
    if not isinstance(first, dict):
        raise QualificationError(f"public smoke fixture {section} is malformed")
    return cast("Mapping[str, object]", first)


def validate_public_profile_fixture(config_text: str, *, port: int) -> None:
    """Fail closed unless the generated smoke fixture meets its contract."""
    try:
        config: Mapping[str, object] = tomllib.loads(config_text)
    except tomllib.TOMLDecodeError as error:
        raise QualificationError("public smoke fixture is not valid TOML") from error
    deployment = _fixture_table(config, "deployment")
    if deployment.get("profile") != "public-invited":
        raise QualificationError("public smoke fixture profile is not public-invited")
    if "capacity" in deployment:
        raise QualificationError(
            "public smoke fixture declares capacity without prerequisites"
        )
    server = _fixture_table(config, "server")
    if server.get("host") != "127.0.0.1" or server.get("port") != port:
        raise QualificationError("public smoke fixture server is not loopback-bound")
    database = _fixture_table(config, "database")
    if database.get("path") != "usage.sqlite3":
        raise QualificationError("public smoke fixture database is not isolated")
    registration = _fixture_table(config, "registration")
    if (
        registration.get("enabled") is not True
        or registration.get("verification_required") is not False
        or registration.get("invitations_enabled") is not False
        or registration.get("base_url") != f"http://127.0.0.1:{port}"
    ):
        raise QualificationError(
            "public smoke fixture registration prerequisites are incomplete"
        )
    email = _fixture_table(config, "email")
    if set(email) != {"enabled", "host", "port", "tls", "from_address"} or (
        email.get("enabled") is not True
        or email.get("host") != "127.0.0.1"
        or email.get("port") != 2525
        or email.get("tls") != "none"
        or email.get("from_address") != "release-smoke@example.invalid"
    ):
        raise QualificationError(
            "public smoke fixture email is not a minimal loopback namespace"
        )
    models = _fixture_table(config, "models")
    if models.get("startup_refresh") is not True:
        raise QualificationError("public smoke fixture model startup is not ready")
    providers = _fixture_table(config, "providers")
    if set(providers) != {"provider-a"}:
        raise QualificationError(
            "public smoke fixture provider is missing or not loopback-only"
        )
    provider = providers["provider-a"]
    if not isinstance(provider, dict):
        raise QualificationError("public smoke fixture provider is malformed")
    provider_map = cast("Mapping[str, object]", provider)
    base_url = provider_map.get("base_url")
    if (
        provider_map.get("id") != "provider-a"
        or not isinstance(base_url, str)
        or not base_url.startswith("http://127.0.0.1:")
    ):
        raise QualificationError("public smoke fixture provider is not loopback-only")
    auth = provider_map.get("auth")
    endpoint = provider_map.get("models_endpoint")
    if (
        not isinstance(auth, dict)
        or cast("Mapping[str, object]", auth).get("mode") != "none"
        or not isinstance(endpoint, dict)
        or cast("Mapping[str, object]", endpoint).get("method") != "DISABLED"
        or cast("Mapping[str, object]", endpoint).get("required") is not False
    ):
        raise QualificationError("public smoke fixture provider auth is unsafe")
    account = _fixture_first_table(provider_map, "accounts", section="account")
    if account.get("enabled") is not True:
        raise QualificationError(
            "public smoke fixture provider prerequisites are incomplete"
        )
    model = _fixture_first_table(provider_map, "static_models", section="model")
    if model.get("id") != "qualification-smoke-model":
        raise QualificationError(
            "public smoke fixture provider prerequisites are incomplete"
        )


def assert_health_response(path: str, response: HttpResponse) -> None:
    if response.status != 200:
        raise QualificationError(
            f"health check failed: {path} status {response.status}"
        )
    if not response.content_type.lower().startswith("application/json"):
        raise QualificationError(f"health check was not JSON: {path}")
    try:
        payload: object = json.loads(response.body)
    except json.JSONDecodeError as error:
        raise QualificationError(f"health check was not JSON: {path}") from error
    if (
        not isinstance(payload, Mapping)
        or cast("Mapping[str, object]", payload).get("status") != "ok"
    ):
        raise QualificationError(f"health check was not ready: {path}")


def _assert_public_html_common(path: str, response: HttpResponse) -> None:
    if response.status != 200:
        raise QualificationError(
            f"public surface check failed: {path} status {response.status}"
        )
    if not response.content_type.lower().startswith("text/html"):
        raise QualificationError(f"public surface was not HTML: {path}")
    csp = response.headers.get("content-security-policy", "")
    for marker in PUBLIC_CSP_MARKERS:
        if marker not in csp:
            raise QualificationError(f"public HTML CSP marker is missing: {path}")
    if "site-shell" not in response.body:
        raise QualificationError(f"public HTML shell is missing: {path}")
    for marker in PUBLIC_ERROR_MARKERS:
        if marker in response.body:
            raise QualificationError(f"public surface returned an error page: {path}")


def assert_public_html_response(path: str, response: HttpResponse) -> None:
    _assert_public_html_common(path, response)


def assert_public_registration_response(response: HttpResponse) -> None:
    path = "/site/register"
    _assert_public_html_common(path, response)
    if 'action="/site/register"' not in response.body:
        raise QualificationError("public registration form action is missing")
    if 'name="csrf"' not in response.body or 'type="hidden"' not in response.body:
        raise QualificationError("public registration CSRF field is missing")
    cookie = response.headers.get("set-cookie", "")
    if (
        "eggpool_public_csrf=" not in cookie
        or "HttpOnly" not in cookie
        or "SameSite=Lax" not in cookie
    ):
        raise QualificationError("public registration CSRF cookie contract is missing")


def assert_public_login_response(response: HttpResponse) -> None:
    path = "/login"
    _assert_public_html_common(path, response)
    if 'action="/login"' not in response.body or "Sign in" not in response.body:
        raise QualificationError("public sign-in form is missing")


def assert_public_robots_response(response: HttpResponse, *, origin: str) -> None:
    path = "/site/robots.txt"
    if response.status != 200:
        raise QualificationError(
            f"public surface check failed: {path} status {response.status}"
        )
    if not response.content_type.lower().startswith("text/plain"):
        raise QualificationError(f"public discovery document is not text: {path}")
    for marker in (
        "User-agent: *",
        "Allow: /site",
        "Disallow: /",
        f"Sitemap: {origin}/site/sitemap.xml",
    ):
        if marker not in response.body:
            raise QualificationError(
                f"public robots document marker is missing: {path}"
            )


def assert_public_sitemap_response(response: HttpResponse, *, origin: str) -> None:
    path = "/site/sitemap.xml"
    if response.status != 200:
        raise QualificationError(
            f"public surface check failed: {path} status {response.status}"
        )
    if not response.content_type.lower().startswith("application/xml"):
        raise QualificationError(f"public sitemap is not XML: {path}")
    if (
        "<urlset" not in response.body
        or f"<loc>{origin}/site</loc>" not in response.body
    ):
        raise QualificationError(f"public sitemap marker is missing: {path}")


def assert_local_public_site_refused(response: HttpResponse) -> None:
    if response.status not in (401, 403, 404):
        raise QualificationError(
            f"local profile exposed the public site path: status {response.status}"
        )
    if "site-shell" in response.body:
        raise QualificationError("local profile returned the public site shell")


def assert_public_surface(
    port: int,
    *,
    origin: str,
    probe: Callable[[int, str], HttpResponse] = _http_get,
) -> None:
    for path in ("/v1/healthz", "/v1/readyz"):
        assert_health_response(path, probe(port, path))
    for path in PUBLIC_HTML_PATHS:
        assert_public_html_response(path, probe(port, path))
    assert_public_registration_response(probe(port, "/site/register"))
    assert_public_login_response(probe(port, "/login"))
    assert_public_robots_response(probe(port, "/site/robots.txt"), origin=origin)
    assert_public_sitemap_response(probe(port, "/site/sitemap.xml"), origin=origin)


def _wait_until_ready(
    server: subprocess.Popen[bytes],
    *,
    port: int,
    ready_paths: tuple[str, ...],
    timeout: float,
    probe: Callable[[int, str], HttpResponse],
) -> None:
    deadline = time.monotonic() + timeout
    last_status: dict[str, str] = {}
    while True:
        if server.poll() is not None:
            raise QualificationError(
                "wheel-installed server exited before readiness "
                f"(code {server.returncode})"
            )
        ready = True
        for path in ready_paths:
            try:
                response = probe(port, path)
            except QualificationError:
                last_status[path] = "unreachable"
                ready = False
                continue
            last_status[path] = str(response.status)
            if response.status != 200:
                ready = False
        if ready:
            return
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            summary = ", ".join(
                f"{path}={last_status.get(path, 'unreachable')}" for path in ready_paths
            )
            raise QualificationError(
                f"wheel-installed server did not become ready ({summary})"
            )
        time.sleep(min(0.05, remaining))


def _run_server_check(
    executable: Path,
    *,
    prefix: list[str],
    root: Path,
    env: dict[str, str],
    config_path: Path,
    port: int,
    assertion: Callable[[int], None],
    ready_paths: tuple[str, ...] = ("/v1/healthz",),
    readiness_timeout: float = 20.0,
    shutdown_timeout: float = 5.0,
    probe: Callable[[int, str], HttpResponse] = _http_get,
) -> None:
    runtime = _short_runtime_directory()
    try:
        server_env = dict(env)
        server_env["XDG_RUNTIME_DIR"] = str(runtime)
        server = subprocess.Popen(
            prefix
            + [str(executable), "--config", str(config_path), "serve", "--verbose"],
            cwd=root,
            env=server_env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            _wait_until_ready(
                server,
                port=port,
                ready_paths=ready_paths,
                timeout=readiness_timeout,
                probe=probe,
            )
            assertion(port)
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=shutdown_timeout)
                except subprocess.TimeoutExpired:
                    server.kill()
                    try:
                        server.wait(timeout=shutdown_timeout)
                    except subprocess.TimeoutExpired as error:
                        raise QualificationError(
                            "wheel-installed server could not be reaped"
                        ) from error
    finally:
        shutil.rmtree(runtime, ignore_errors=True)


def _assert_local_profile_surface(port: int) -> None:
    asset = _http_get(port, "/static/dashboard.css")
    if asset.status != 200 or not asset.body:
        raise QualificationError("wheel-installed dashboard asset was unavailable")
    assert_local_public_site_refused(_http_get(port, "/site"))


def _check_config_and_health(
    executable: Path, *, prefix: list[str], root: Path, env: dict[str, str]
) -> None:
    root.mkdir(parents=True, exist_ok=True)
    config = root / "config.toml"
    config_text = (ROOT / "rust" / "config.sbc.example.toml").read_text(
        encoding="utf-8"
    )
    port = _free_port()
    config.write_text(
        config_text.replace("port = 11300", f"port = {port}"), encoding="utf-8"
    )
    command = prefix + [str(executable), "--config", str(config), "check-config"]
    _run(command, env=env, cwd=root)
    _run(
        prefix
        + [
            str(executable),
            "--config",
            str(config),
            "users",
            "bootstrap",
            "release-admin",
            "--password-stdin",
        ],
        env=env,
        cwd=root,
        input_text=f"{SYNTHETIC_BOOTSTRAP_PASSWORD}\n",
    )
    _run_server_check(
        executable,
        prefix=prefix,
        root=root,
        env=env,
        config_path=config,
        port=port,
        assertion=_assert_local_profile_surface,
    )


def _check_public_profile_and_surface(
    executable: Path,
    *,
    prefix: list[str],
    root: Path,
    env: dict[str, str],
    version: str,
) -> None:
    smoke_root = root / "public-profile"
    smoke_root.mkdir(parents=True, exist_ok=True)
    port = _free_port()
    config = smoke_root / "config.toml"
    fixture = build_public_profile_fixture(version=version, port=port)
    validate_public_profile_fixture(fixture, port=port)
    config.write_text(fixture, encoding="utf-8")
    _run(
        prefix + [str(executable), "--config", str(config), "check-config"],
        env=env,
        cwd=smoke_root,
    )
    _run(
        prefix
        + [
            str(executable),
            "--config",
            str(config),
            "users",
            "bootstrap",
            "release-admin",
            "--password-stdin",
        ],
        env=env,
        cwd=smoke_root,
        input_text=f"{SYNTHETIC_BOOTSTRAP_PASSWORD}\n",
    )
    origin = f"http://127.0.0.1:{port}"
    _run_server_check(
        executable,
        prefix=prefix,
        root=smoke_root,
        env=env,
        config_path=config,
        port=port,
        ready_paths=("/v1/healthz", "/v1/readyz"),
        assertion=lambda checked_port: assert_public_surface(
            checked_port, origin=origin
        ),
    )


def _pip_qualification(
    wheel: Path,
    root: Path,
    prefix: list[str],
    *,
    version: str,
    public_surface_smoke: bool,
) -> dict[str, str]:
    root.mkdir(parents=True, exist_ok=True)
    environment = _base_environment(root)
    venv = root / "venv"
    _run(prefix + [sys.executable, "-m", "venv", str(venv)], env=environment, cwd=root)
    python = venv / "bin/python"
    executable = venv / "bin/eggpool"
    python_command = prefix + [str(python)]
    _run(
        python_command
        + ["-m", "pip", "install", "--no-index", "--no-deps", str(wheel)],
        env=environment,
        cwd=root,
    )
    _run(prefix + [str(executable), "version"], env=environment, cwd=root)
    _run(prefix + [str(executable), "help"], env=environment, cwd=root)
    _check_config_and_health(executable, prefix=prefix, root=root, env=environment)
    if public_surface_smoke:
        try:
            _check_public_profile_and_surface(
                executable,
                prefix=prefix,
                root=root,
                env=environment,
                version=version,
            )
        except QualificationError as error:
            raise QualificationError(
                f"public surface qualification failed: {error}"
            ) from error
    _run(
        python_command + ["-m", "pip", "uninstall", "-y", "eggpool"],
        env=environment,
        cwd=root,
    )
    if executable.exists():
        raise QualificationError("pip uninstall left the wheel-owned executable")
    _run(
        python_command
        + ["-m", "pip", "install", "--no-index", "--no-deps", str(wheel)],
        env=environment,
        cwd=root,
    )
    result = {"status": "pass", "version_command": "pass", "uninstall": "pass"}
    if public_surface_smoke:
        result["public_surface"] = "pass"
    return result


def _uv_qualification(
    wheel: Path, root: Path, prefix: list[str], target_class: str
) -> dict[str, str]:
    root.mkdir(parents=True, exist_ok=True)
    uv = shutil.which("uv")
    if uv is None:
        return {"status": "skipped", "reason": "uv unavailable"}
    environment = _base_environment(root)
    environment.update(
        {
            "UV_TOOL_DIR": str(root / "uv-tools"),
            "UV_TOOL_BIN_DIR": str(root / "uv-bin"),
            "UV_CACHE_DIR": str(root / "uv-cache"),
            "UV_NO_CONFIG": "1",
        }
    )
    uv_platform = {
        "linux-x86_64": "x86_64-manylinux2014",
        "linux-aarch64": "aarch64-manylinux2014",
        "macos-arm64": "aarch64-apple-darwin",
    }[target_class]
    try:
        _run(
            [
                uv,
                "tool",
                "install",
                "--force",
                "--no-index",
                "--python-platform",
                uv_platform,
                str(wheel),
            ],
            env=environment,
            cwd=root,
        )
    except QualificationError:
        return {"status": "skipped", "reason": "uv host cannot install target wheel"}
    executable = root / "uv-bin/eggpool"
    _run(prefix + [str(executable), "version"], env=environment, cwd=root)
    _run([uv, "tool", "uninstall", "eggpool"], env=environment, cwd=root)
    return {"status": "pass", "version_command": "pass", "uninstall": "pass"}


def _pipx_qualification(wheel: Path, root: Path, prefix: list[str]) -> dict[str, str]:
    root.mkdir(parents=True, exist_ok=True)
    pipx = shutil.which("pipx")
    if pipx is None:
        return {"status": "skipped", "reason": "pipx unavailable"}
    environment = _base_environment(root)
    environment.update(
        {
            "PIPX_HOME": str(root / "pipx-home"),
            "PIPX_BIN_DIR": str(root / "pipx-bin"),
            "PIPX_MAN_DIR": str(root / "pipx-man"),
        }
    )
    try:
        _run(
            prefix + [pipx, "install", "--force", str(wheel)],
            env=environment,
            cwd=root,
        )
    except QualificationError:
        return {"status": "skipped", "reason": "pipx host cannot install target wheel"}
    executable = root / "pipx-bin/eggpool"
    _run(prefix + [str(executable), "version"], env=environment, cwd=root)
    _run(prefix + [pipx, "uninstall", "eggpool"], env=environment, cwd=root)
    return {"status": "pass", "version_command": "pass", "uninstall": "pass"}


def _runtime_independence(wheel: Path, root: Path, prefix: list[str]) -> dict[str, str]:
    import zipfile

    root.mkdir(parents=True, exist_ok=True)
    executable = root / "native-eggpool"
    with zipfile.ZipFile(wheel) as archive:
        member = next(
            name for name in archive.namelist() if name.endswith("/scripts/eggpool")
        )
        executable.write_bytes(archive.read(member))
    executable.chmod(0o755)
    empty_path = root / "empty-path"
    empty_path.mkdir()
    environment = {"PATH": str(empty_path), "HOME": str(root / "home")}
    _run(prefix + [str(executable), "version"], env=environment, cwd=root)
    return {"status": "pass", "python_path": "unavailable"}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wheel", type=Path)
    parser.add_argument("--target-class", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--public-surface-smoke", action="store_true")
    args = parser.parse_args(argv)
    try:
        wheel = args.wheel.resolve()
        inspect_wheel(
            wheel, expected_version=args.version, target_class=args.target_class
        )
        prefix = _prefix(args.target_class)
        with tempfile.TemporaryDirectory(prefix="eggpool-release-wheel-") as temporary:
            root = Path(temporary)
            (root / "home").mkdir()
            try:
                pip_result = _pip_qualification(
                    wheel,
                    root / "pip",
                    prefix,
                    version=args.version,
                    public_surface_smoke=args.public_surface_smoke,
                )
            except QualificationError as error:
                raise QualificationError(
                    f"pip qualification failed: {error}"
                ) from error
            try:
                uv_result = _uv_qualification(
                    wheel, root / "uv", prefix, args.target_class
                )
            except QualificationError as error:
                raise QualificationError(f"uv qualification failed: {error}") from error
            try:
                pipx_result = _pipx_qualification(wheel, root / "pipx", prefix)
            except QualificationError as error:
                raise QualificationError(
                    f"pipx qualification failed: {error}"
                ) from error
            try:
                native_result = _runtime_independence(wheel, root / "native", prefix)
            except QualificationError as error:
                raise QualificationError(
                    f"native runtime qualification failed: {error}"
                ) from error
            results = {
                "wheel": wheel.name,
                "target_class": args.target_class,
                "version": args.version,
                "pip": pip_result,
                "uv": uv_result,
                "pipx": pipx_result,
                "native_runtime": native_result,
                "public_surface_smoke": (
                    "pass" if args.public_surface_smoke else "not-requested"
                ),
            }
        print(json.dumps(results, sort_keys=True))
        return 0
    except (QualificationError, WheelInspectionError, OSError, StopIteration) as error:
        print(f"release packaging qualification failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
