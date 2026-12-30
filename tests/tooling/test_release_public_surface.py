"""Deterministic packaged public-surface qualification and workflow gate tests."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

import pytest

from scripts import qualify_release_wheel as release_wheel
from scripts.qualify_release_wheel import (
    PUBLIC_CSP_MARKERS,
    PUBLIC_HTML_PATHS,
    HttpResponse,
    QualificationError,
    _check_public_profile_and_surface,
    _pip_qualification,
    _run_server_check,
    _wait_until_ready,
    assert_health_response,
    assert_local_public_site_refused,
    assert_public_html_response,
    assert_public_login_response,
    assert_public_registration_response,
    assert_public_robots_response,
    assert_public_sitemap_response,
    assert_public_surface,
    build_public_profile_fixture,
    validate_public_profile_fixture,
)
from scripts.qualify_release_wheel import (
    main as qualify_release_main,
)
from scripts.validate_release_workflow import (
    WorkflowValidationError,
    job_blocks,
    validate_workflow_text,
)

ROOT = Path(__file__).parents[2]
WORKFLOW = ROOT / ".github/workflows/release.yml"
CATALOG = ROOT / "rust/assets/catalog/installable-releases.json"


def _catalog_version() -> str:
    catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
    authority = catalog["version_authority"]
    return str(authority["native_release_version"])


WHEEL_JOBS = (
    ("build-wheel-linux-x86-64", "linux-x86_64"),
    ("build-wheel-linux-aarch64", "linux-aarch64"),
    ("build-wheel-macos-arm64", "macos-arm64"),
)
ORIGIN = "http://127.0.0.1:18080"


def _csp() -> str:
    return "; ".join(PUBLIC_CSP_MARKERS)


def _health_response(status: int = 200, body: str = '{"status":"ok"}') -> HttpResponse:
    return HttpResponse(
        status=status,
        content_type="application/json; charset=utf-8",
        headers={},
        body=body,
    )


def _html_response(
    body: str = '<!doctype html><html><body class="site-shell">ok</body></html>',
    *,
    status: int = 200,
    content_type: str = "text/html; charset=utf-8",
    csp: str | None = None,
) -> HttpResponse:
    return HttpResponse(
        status=status,
        content_type=content_type,
        headers={"content-security-policy": _csp() if csp is None else csp},
        body=body,
    )


def _registration_response(
    *,
    body: str | None = None,
    cookie: str = (
        "eggpool_public_csrf=abc; Path=/; HttpOnly; SameSite=Lax; Max-Age=1800"
    ),
) -> HttpResponse:
    default_body = (
        '<!doctype html><html><body class="site-shell">'
        '<form method="post" action="/site/register">'
        '<input type="hidden" name="csrf" value="token">'
        "</form></body></html>"
    )
    return HttpResponse(
        status=200,
        content_type="text/html; charset=utf-8",
        headers={
            "content-security-policy": _csp(),
            "set-cookie": cookie,
        },
        body=default_body if body is None else body,
    )


def _login_response(*, body: str | None = None) -> HttpResponse:
    default_body = (
        '<!doctype html><html><body class="site-shell">'
        '<form method="post" action="/login">'
        "<button>Sign in</button></form></body></html>"
    )
    return _html_response(default_body if body is None else body)


def _robots_body(origin: str = ORIGIN) -> str:
    return (
        "User-agent: *\n"
        "Allow: /site\n"
        "Disallow: /\n"
        f"Sitemap: {origin}/site/sitemap.xml\n"
    )


def _robots_response(
    *,
    body: str | None = None,
    status: int = 200,
    content_type: str = "text/plain; charset=utf-8",
) -> HttpResponse:
    return HttpResponse(
        status=status,
        content_type=content_type,
        headers={},
        body=_robots_body() if body is None else body,
    )


def _sitemap_body(origin: str = ORIGIN) -> str:
    return (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
        f"<url><loc>{origin}/site</loc></url></urlset>"
    )


def _sitemap_response(
    *,
    body: str | None = None,
    status: int = 200,
    content_type: str = "application/xml; charset=utf-8",
) -> HttpResponse:
    return HttpResponse(
        status=status,
        content_type=content_type,
        headers={},
        body=_sitemap_body() if body is None else body,
    )


def test_public_profile_fixture_is_minimal_loopback_only_and_inherits_capacity() -> (
    None
):
    text = build_public_profile_fixture(version=_catalog_version(), port=18080)
    config = tomllib.loads(text)
    assert config["deployment"] == {"profile": "public-invited"}
    assert "capacity" not in config["deployment"]
    assert config["server"] == {"host": "127.0.0.1", "port": 18080}
    assert config["database"] == {"path": "usage.sqlite3"}
    assert config["registration"] == {
        "enabled": True,
        "verification_required": False,
        "invitations_enabled": False,
        "base_url": ORIGIN,
    }
    assert config["email"] == {
        "enabled": True,
        "host": "127.0.0.1",
        "port": 2525,
        "tls": "none",
        "from_address": "release-smoke@example.invalid",
    }
    assert set(config["email"]) == {
        "enabled",
        "host",
        "port",
        "tls",
        "from_address",
    }
    assert config["models"] == {"startup_refresh": True}
    providers = config["providers"]
    assert list(providers) == ["provider-a"]
    provider = providers["provider-a"]
    assert provider["id"] == "provider-a"
    assert provider["base_url"] == "http://127.0.0.1:9/v1"
    assert provider["protocols"] == ["openai"]
    assert provider["auth"] == {"mode": "none"}
    assert provider["models_endpoint"] == {
        "method": "DISABLED",
        "path": "/models",
        "required": False,
    }
    assert provider["accounts"] == [
        {"name": "account-a", "enabled": True, "weight": 1.0}
    ]
    assert provider["static_models"] == [
        {
            "id": "qualification-smoke-model",
            "protocol": "openai",
            "max_context_tokens": 4096,
            "max_input_tokens": 4096,
            "max_output_tokens": 64,
        }
    ]
    urls = re.findall(r"https?://[^\s\"']+", text)
    assert urls
    assert all(url.startswith("http://127.0.0.1:") for url in urls)
    assert "https://" not in text
    assert (
        re.search(
            r"(?m)^\s*(password|api_key|secret|token)\s*=",
            text,
            re.IGNORECASE,
        )
        is None
    )
    assert "example.invalid" in text
    validate_public_profile_fixture(text, port=18080)


@pytest.mark.parametrize(
    "version", ["", "v0.9.0", "0.9", "0.9.0.1", "0.9.0-rc1", "latest"]
)
def test_public_profile_fixture_rejects_malformed_versions(version: str) -> None:
    with pytest.raises(QualificationError, match="version is malformed"):
        build_public_profile_fixture(version=version, port=18080)


@pytest.mark.parametrize("port", [0, -1, 65536])
def test_public_profile_fixture_rejects_invalid_ports(port: int) -> None:
    with pytest.raises(QualificationError, match="port is out of range"):
        build_public_profile_fixture(version=_catalog_version(), port=port)


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (lambda text: "not valid toml", "not valid TOML"),
        (
            lambda text: text.replace(
                '[deployment]\nprofile = "public-invited"\n', "", 1
            ),
            "no deployment section",
        ),
        (
            lambda text: text.replace(
                'profile = "public-invited"', 'profile = "local"', 1
            ),
            "profile is not public-invited",
        ),
        (
            lambda text: text.replace(
                'profile = "public-invited"',
                'profile = "public-invited"\ncapacity = "public"',
                1,
            ),
            "declares capacity without prerequisites",
        ),
        (
            lambda text: text.replace('host = "127.0.0.1"', 'host = "0.0.0.0"', 1),
            "server is not loopback-bound",
        ),
        (
            lambda text: text.replace(
                'path = "usage.sqlite3"', 'path = "/tmp/usage.sqlite3"', 1
            ),
            "database is not isolated",
        ),
        (
            lambda text: text.replace(
                "[registration]\nenabled = true",
                "[registration]\nenabled = false",
                1,
            ),
            "registration prerequisites are incomplete",
        ),
        (
            lambda text: text.replace(
                f'base_url = "{ORIGIN}"', 'base_url = "https://eggpool.example"', 1
            ),
            "registration prerequisites are incomplete",
        ),
        (
            lambda text: text.replace(
                "[email]\nenabled = true", "[email]\nenabled = false", 1
            ),
            "email is not a minimal loopback namespace",
        ),
        (
            lambda text: text.replace(
                'from_address = "release-smoke@example.invalid"',
                'from_address = "release-smoke@example.invalid"\nusername = "user"',
                1,
            ),
            "email is not a minimal loopback namespace",
        ),
        (
            lambda text: text.replace(
                "startup_refresh = true", "startup_refresh = false", 1
            ),
            "model startup is not ready",
        ),
        (
            lambda text: text.replace(
                'base_url = "http://127.0.0.1:9/v1"',
                'base_url = "https://api.example.com/v1"',
                1,
            ),
            "provider is not loopback-only",
        ),
        (
            lambda text: text.replace('mode = "none"', 'mode = "bearer"', 1),
            "provider auth is unsafe",
        ),
        (
            lambda text: text.replace('method = "DISABLED"', 'method = "GET"', 1),
            "provider auth is unsafe",
        ),
        (
            lambda text: text.replace(
                'name = "account-a"\nenabled = true',
                'name = "account-a"\nenabled = false',
                1,
            ),
            "provider prerequisites are incomplete",
        ),
        (
            lambda text: text.replace(
                'id = "qualification-smoke-model"', 'id = "other-model"', 1
            ),
            "provider prerequisites are incomplete",
        ),
    ],
)
def test_public_profile_fixture_validator_rejects_missing_prerequisites(
    mutation: object, message: str
) -> None:
    text = build_public_profile_fixture(version=_catalog_version(), port=18080)
    mutated = mutation(text)  # type: ignore[operator]
    assert mutated != text
    with pytest.raises(QualificationError, match=message):
        validate_public_profile_fixture(mutated, port=18080)


def test_public_profile_fixture_validator_checks_requested_port() -> None:
    text = build_public_profile_fixture(version=_catalog_version(), port=18080)
    with pytest.raises(QualificationError, match="server is not loopback-bound"):
        validate_public_profile_fixture(text, port=18081)


def test_health_assertion_accepts_json_ok_and_rejects_failures() -> None:
    assert_health_response("/v1/healthz", _health_response())
    assert_health_response(
        "/v1/readyz",
        _health_response(body='{"status":"ok","version":"0.9.0"}'),
    )
    with pytest.raises(QualificationError, match="health check failed"):
        assert_health_response("/v1/healthz", _health_response(503))
    with pytest.raises(QualificationError, match="health check failed"):
        assert_health_response("/v1/readyz", _health_response(503))
    with pytest.raises(QualificationError, match="was not JSON"):
        assert_health_response(
            "/v1/healthz",
            HttpResponse(200, "text/plain", {}, '{"status":"ok"}'),
        )
    with pytest.raises(QualificationError, match="was not JSON"):
        assert_health_response("/v1/healthz", _health_response(body="not json"))
    with pytest.raises(QualificationError, match="was not ready"):
        assert_health_response(
            "/v1/healthz", _health_response(body='{"status":"degraded"}')
        )
    with pytest.raises(QualificationError, match="was not ready"):
        assert_health_response("/v1/healthz", _health_response(body="[]"))


def test_public_html_assertion_requires_shell_csp_and_no_error_page() -> None:
    assert_public_html_response("/site", _html_response())
    assert_public_html_response("/site/pricing", _html_response())
    with pytest.raises(QualificationError, match="status 404"):
        assert_public_html_response("/site", _html_response(status=404))
    with pytest.raises(QualificationError, match="was not HTML"):
        assert_public_html_response("/site", _html_response(content_type="text/plain"))
    with pytest.raises(QualificationError, match="shell is missing"):
        assert_public_html_response(
            "/site", _html_response(body="<html><body>error</body></html>")
        )
    for marker in ("Internal Server Error", "Public site unavailable"):
        with pytest.raises(QualificationError, match="returned an error page"):
            assert_public_html_response(
                "/site",
                _html_response(
                    body=f'<html><body class="site-shell">{marker}</body></html>'
                ),
            )


@pytest.mark.parametrize("marker", PUBLIC_CSP_MARKERS)
def test_public_html_assertion_requires_each_csp_marker(marker: str) -> None:
    csp = "; ".join(value for value in PUBLIC_CSP_MARKERS if value != marker)
    with pytest.raises(QualificationError, match="CSP marker is missing"):
        assert_public_html_response("/site", _html_response(csp=csp))


def test_public_registration_assertion_requires_form_csrf_and_cookie() -> None:
    assert_public_registration_response(_registration_response())
    base = (
        '<!doctype html><html><body class="site-shell">'
        '<form method="post" action="/site/register">'
        '<input type="hidden" name="csrf" value="token">'
        "</form></body></html>"
    )
    with pytest.raises(QualificationError, match="form action is missing"):
        assert_public_registration_response(
            _registration_response(body=base.replace("/site/register", "/register"))
        )
    with pytest.raises(QualificationError, match="CSRF field is missing"):
        assert_public_registration_response(
            _registration_response(body=base.replace(' name="csrf"', ""))
        )
    with pytest.raises(QualificationError, match="CSRF field is missing"):
        assert_public_registration_response(
            _registration_response(body=base.replace(' type="hidden"', ""))
        )
    for cookie in (
        "Path=/; HttpOnly; SameSite=Lax",
        "eggpool_public_csrf=abc; Path=/; SameSite=Lax",
        "eggpool_public_csrf=abc; Path=/; HttpOnly; SameSite=Strict",
        "other=abc; Path=/; HttpOnly; SameSite=Lax",
    ):
        with pytest.raises(QualificationError, match="CSRF cookie contract is missing"):
            assert_public_registration_response(_registration_response(cookie=cookie))


def test_public_login_assertion_requires_sign_in_form() -> None:
    assert_public_login_response(_login_response())
    with pytest.raises(QualificationError, match="sign-in form is missing"):
        assert_public_login_response(
            _login_response(body='<html><body class="site-shell">login</body></html>')
        )
    with pytest.raises(QualificationError, match="sign-in form is missing"):
        assert_public_login_response(
            _login_response(
                body=(
                    '<html><body class="site-shell">'
                    '<form action="/login"></form>'
                    "</body></html>"
                )
            )
        )


def test_public_robots_assertion_requires_all_markers() -> None:
    assert_public_robots_response(_robots_response(), origin=ORIGIN)
    for marker in (
        "User-agent: *",
        "Allow: /site",
        "Disallow: /",
        f"Sitemap: {ORIGIN}/site/sitemap.xml",
    ):
        body = _robots_body().replace(marker, "")
        with pytest.raises(
            QualificationError, match="robots document marker is missing"
        ):
            assert_public_robots_response(_robots_response(body=body), origin=ORIGIN)
    with pytest.raises(QualificationError, match="status 503"):
        assert_public_robots_response(_robots_response(status=503), origin=ORIGIN)
    with pytest.raises(QualificationError, match="discovery document is not text"):
        assert_public_robots_response(
            _robots_response(content_type="text/html"), origin=ORIGIN
        )


def test_public_sitemap_assertion_requires_xml_and_origin() -> None:
    assert_public_sitemap_response(_sitemap_response(), origin=ORIGIN)
    for body in (
        _sitemap_body().replace("<urlset", "<set"),
        _sitemap_body().replace(f"<loc>{ORIGIN}/site</loc>", "<loc></loc>"),
        _sitemap_body(origin="http://127.0.0.1:18081"),
    ):
        with pytest.raises(QualificationError, match="sitemap marker is missing"):
            assert_public_sitemap_response(_sitemap_response(body=body), origin=ORIGIN)
    with pytest.raises(QualificationError, match="status 500"):
        assert_public_sitemap_response(_sitemap_response(status=500), origin=ORIGIN)
    with pytest.raises(QualificationError, match="sitemap is not XML"):
        assert_public_sitemap_response(
            _sitemap_response(content_type="text/html"), origin=ORIGIN
        )


@pytest.mark.parametrize("status", [401, 403, 404])
def test_local_profile_refusal_accepts_only_refused_responses(status: int) -> None:
    assert_local_public_site_refused(
        HttpResponse(status, "text/plain; charset=utf-8", {}, "not found")
    )


def test_local_profile_refusal_rejects_exposed_public_site() -> None:
    with pytest.raises(QualificationError, match="exposed the public site path"):
        assert_local_public_site_refused(
            HttpResponse(200, "text/html", {}, "<html>dashboard</html>")
        )
    with pytest.raises(QualificationError, match="exposed the public site path"):
        assert_local_public_site_refused(
            HttpResponse(500, "text/plain", {}, "server error")
        )
    with pytest.raises(QualificationError, match="returned the public site shell"):
        assert_local_public_site_refused(
            HttpResponse(
                404,
                "text/html",
                {},
                '<html><body class="site-shell"></body></html>',
            )
        )


def test_public_surface_probes_every_required_route_on_the_requested_port() -> None:
    responses: dict[str, HttpResponse] = {
        "/v1/healthz": _health_response(),
        "/v1/readyz": _health_response(),
        **{path: _html_response() for path in PUBLIC_HTML_PATHS},
        "/site/register": _registration_response(),
        "/login": _login_response(),
        "/site/robots.txt": _robots_response(),
        "/site/sitemap.xml": _sitemap_response(),
    }
    calls: list[tuple[int, str]] = []

    def probe(port: int, path: str) -> HttpResponse:
        calls.append((port, path))
        return responses[path]

    assert_public_surface(18080, origin=ORIGIN, probe=probe)
    expected_paths = (
        "/v1/healthz",
        "/v1/readyz",
        *PUBLIC_HTML_PATHS,
        "/site/register",
        "/login",
        "/site/robots.txt",
        "/site/sitemap.xml",
    )
    assert calls == [(18080, path) for path in expected_paths]


def test_public_surface_fails_on_error_or_missing_marker() -> None:
    responses: dict[str, HttpResponse] = {
        "/v1/healthz": _health_response(),
        "/v1/readyz": _health_response(),
        **{path: _html_response() for path in PUBLIC_HTML_PATHS},
        "/site/register": _registration_response(),
        "/login": _login_response(),
        "/site/robots.txt": _robots_response(),
        "/site/sitemap.xml": _sitemap_response(),
    }
    responses["/site/pricing"] = _html_response(status=500)
    with pytest.raises(QualificationError, match="status 500"):
        assert_public_surface(
            18080, origin=ORIGIN, probe=lambda _port, path: responses[path]
        )
    responses["/site/pricing"] = _html_response()
    responses["/login"] = _login_response(
        body='<html><body class="site-shell">no form</body></html>'
    )
    with pytest.raises(QualificationError, match="sign-in form is missing"):
        assert_public_surface(
            18080, origin=ORIGIN, probe=lambda _port, path: responses[path]
        )
    responses["/login"] = _login_response()
    del responses["/site/models"]
    with pytest.raises(KeyError):
        assert_public_surface(
            18080, origin=ORIGIN, probe=lambda _port, path: responses[path]
        )


def _stop_process(process: subprocess.Popen[bytes]) -> None:
    if process.poll() is None:
        process.kill()
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)


def test_wait_until_ready_observes_both_ready_paths() -> None:
    process = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
    try:
        calls: list[tuple[int, str]] = []

        def probe(port: int, path: str) -> HttpResponse:
            calls.append((port, path))
            return _health_response()

        _wait_until_ready(
            process,
            port=18080,
            ready_paths=("/v1/healthz", "/v1/readyz"),
            timeout=5.0,
            probe=probe,
        )
        assert calls == [(18080, "/v1/healthz"), (18080, "/v1/readyz")]
    finally:
        _stop_process(process)


def test_wait_until_ready_reports_early_exit() -> None:
    process = subprocess.Popen([sys.executable, "-c", "import sys; sys.exit(7)"])
    try:
        with pytest.raises(
            QualificationError, match="exited before readiness \\(code 7\\)"
        ):
            _wait_until_ready(
                process,
                port=18080,
                ready_paths=("/v1/healthz",),
                timeout=5.0,
                probe=lambda _port, _path: _health_response(503),
            )
    finally:
        _stop_process(process)


def test_wait_until_ready_bounds_health_and_ready_timeouts() -> None:
    process = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
    try:
        with pytest.raises(
            QualificationError,
            match="did not become ready \\(/v1/healthz=503\\)",
        ):
            _wait_until_ready(
                process,
                port=18080,
                ready_paths=("/v1/healthz",),
                timeout=0.0,
                probe=lambda _port, _path: _health_response(503),
            )
        with pytest.raises(
            QualificationError,
            match="/v1/readyz=503",
        ):
            _wait_until_ready(
                process,
                port=18080,
                ready_paths=("/v1/healthz", "/v1/readyz"),
                timeout=0.0,
                probe=lambda _port, path: (
                    _health_response(200)
                    if path == "/v1/healthz"
                    else _health_response(503)
                ),
            )
        with pytest.raises(
            QualificationError,
            match="did not become ready \\(/v1/healthz=unreachable\\)",
        ):

            def unreachable(port: int, path: str) -> HttpResponse:
                raise QualificationError("public surface request failed: " + path)

            _wait_until_ready(
                process,
                port=18080,
                ready_paths=("/v1/healthz",),
                timeout=0.0,
                probe=unreachable,
            )
    finally:
        _stop_process(process)


_STUB_SERVER = """\
import os
import signal
import time
from pathlib import Path

Path(os.environ["PIDFILE"]).write_text(str(os.getpid()), encoding="utf-8")
signal.signal(signal.SIGTERM, signal.SIG_IGN)
time.sleep(60)
"""


def _wait_for_pidfile_probe(pidfile: Path):
    def probe(port: int, path: str) -> HttpResponse:
        del port, path
        try:
            value = pidfile.read_text(encoding="utf-8").strip()
        except OSError:
            value = ""
        if value.isdigit():
            return _health_response()
        return _health_response(503)

    return probe


def test_run_server_check_kills_and_reaps_sigterm_ignoring_child(
    tmp_path: Path,
) -> None:
    script = tmp_path / "stub_server.py"
    script.write_text(_STUB_SERVER, encoding="utf-8")
    pidfile = tmp_path / "pid.txt"
    env = {"PIDFILE": str(pidfile), "PATH": os.environ.get("PATH", "")}
    _run_server_check(
        script,
        prefix=[sys.executable],
        root=tmp_path,
        env=env,
        config_path=tmp_path / "config.toml",
        port=18080,
        assertion=lambda _port: None,
        readiness_timeout=5.0,
        shutdown_timeout=0.2,
        probe=_wait_for_pidfile_probe(pidfile),
    )
    assert pidfile.exists()
    pid = int(pidfile.read_text(encoding="utf-8"))
    with pytest.raises(ProcessLookupError):
        os.kill(pid, 0)


def test_run_server_check_cleans_up_after_assertion_failure(tmp_path: Path) -> None:
    script = tmp_path / "stub_server.py"
    script.write_text(_STUB_SERVER, encoding="utf-8")
    pidfile = tmp_path / "pid.txt"
    env = {"PIDFILE": str(pidfile), "PATH": os.environ.get("PATH", "")}

    def failing_assertion(_port: int) -> None:
        raise QualificationError("public assertion failed")

    with pytest.raises(QualificationError, match="public assertion failed"):
        _run_server_check(
            script,
            prefix=[sys.executable],
            root=tmp_path,
            env=env,
            config_path=tmp_path / "config.toml",
            port=18080,
            assertion=failing_assertion,
            readiness_timeout=5.0,
            shutdown_timeout=0.2,
            probe=_wait_for_pidfile_probe(pidfile),
        )
    pid = int(pidfile.read_text(encoding="utf-8"))
    with pytest.raises(ProcessLookupError):
        os.kill(pid, 0)


_RUNTIME_ENV_SERVER = """\
import os
import time
from pathlib import Path

Path(os.environ["PIDFILE"]).write_text(str(os.getpid()), encoding="utf-8")
Path(os.environ["RUNTIME_FILE"]).write_text(
    os.environ.get("XDG_RUNTIME_DIR", ""), encoding="utf-8"
)
time.sleep(60)
"""


def test_run_server_check_uses_bounded_private_runtime_directory(
    tmp_path: Path,
) -> None:
    script = tmp_path / "runtime_server.py"
    script.write_text(_RUNTIME_ENV_SERVER, encoding="utf-8")
    runtimes: list[Path] = []
    for index in range(2):
        pidfile = tmp_path / f"pid-{index}.txt"
        runtime_file = tmp_path / f"runtime-{index}.txt"
        env = {
            "PIDFILE": str(pidfile),
            "RUNTIME_FILE": str(runtime_file),
            "XDG_RUNTIME_DIR": str(tmp_path / "long-xdg-runtime"),
            "PATH": os.environ.get("PATH", ""),
        }

        def assertion(_port: int, runtime_file: Path = runtime_file) -> None:
            value = runtime_file.read_text(encoding="utf-8")
            assert value
            assert value != str(tmp_path / "long-xdg-runtime")
            assert len(os.fsencode(value + "/eggpool/eggpool.sock")) <= 103
            runtimes.append(Path(value))

        _run_server_check(
            script,
            prefix=[sys.executable],
            root=tmp_path,
            env=env,
            config_path=tmp_path / "config.toml",
            port=18080,
            assertion=assertion,
            readiness_timeout=5.0,
            shutdown_timeout=0.2,
            probe=_wait_for_pidfile_probe(pidfile),
        )
    assert len(runtimes) == 2
    assert runtimes[0] != runtimes[1]
    for runtime in runtimes:
        assert not runtime.exists()

    pidfile = tmp_path / "pid-fail.txt"
    runtime_file = tmp_path / "runtime-fail.txt"
    env = {
        "PIDFILE": str(pidfile),
        "RUNTIME_FILE": str(runtime_file),
        "XDG_RUNTIME_DIR": str(tmp_path / "long-xdg-runtime"),
        "PATH": os.environ.get("PATH", ""),
    }
    failed_runtime: list[Path] = []

    def failing_assertion(_port: int) -> None:
        value = runtime_file.read_text(encoding="utf-8")
        failed_runtime.append(Path(value))
        raise QualificationError("runtime assertion failed")

    with pytest.raises(QualificationError, match="runtime assertion failed"):
        _run_server_check(
            script,
            prefix=[sys.executable],
            root=tmp_path,
            env=env,
            config_path=tmp_path / "config.toml",
            port=18080,
            assertion=failing_assertion,
            readiness_timeout=5.0,
            shutdown_timeout=0.2,
            probe=_wait_for_pidfile_probe(pidfile),
        )
    assert len(failed_runtime) == 1
    assert not failed_runtime[0].exists()


def test_run_server_check_reports_early_child_exit(tmp_path: Path) -> None:
    script = tmp_path / "exit_server.py"
    script.write_text("import sys; sys.exit(9)\n", encoding="utf-8")
    with pytest.raises(
        QualificationError, match="exited before readiness \\(code 9\\)"
    ):
        _run_server_check(
            script,
            prefix=[sys.executable],
            root=tmp_path,
            env={"PATH": os.environ.get("PATH", "")},
            config_path=tmp_path / "config.toml",
            port=18080,
            assertion=lambda _port: None,
            readiness_timeout=5.0,
            shutdown_timeout=0.2,
            probe=lambda _port, _path: _health_response(503),
        )


def test_run_server_check_reports_unreapable_child(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    class StubbornProcess:
        def poll(self) -> None:
            return None

        def terminate(self) -> None:
            return None

        def kill(self) -> None:
            return None

        def wait(self, timeout: float | None = None) -> int:
            raise subprocess.TimeoutExpired(cmd="stub", timeout=timeout or 0)

    monkeypatch.setattr(
        release_wheel.subprocess,
        "Popen",
        lambda *_args, **_kwargs: StubbornProcess(),
    )
    with pytest.raises(QualificationError, match="could not be reaped"):
        _run_server_check(
            Path("/unused"),
            prefix=[],
            root=tmp_path,
            env={},
            config_path=tmp_path / "config.toml",
            port=18080,
            assertion=lambda _port: None,
            probe=lambda _port, _path: _health_response(),
        )


def test_public_profile_smoke_writes_loopback_fixture_and_bootstraps(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    commands: list[tuple[list[str], str | None]] = []

    def fake_run(
        command: list[str],
        *,
        env: dict[str, str],
        cwd: Path | None = None,
        input_text: str | None = None,
    ) -> None:
        del env, cwd
        commands.append((command, input_text))

    checked: dict[str, object] = {}

    def fake_server(executable: Path, **kwargs: object) -> None:
        del executable
        checked.update(kwargs)

    monkeypatch.setattr(release_wheel, "_run", fake_run)
    monkeypatch.setattr(release_wheel, "_run_server_check", fake_server)
    _check_public_profile_and_surface(
        Path("/bin/eggpool"),
        prefix=[],
        root=tmp_path,
        env={},
        version=_catalog_version(),
    )
    config_path = checked["config_path"]
    port = checked["port"]
    assert isinstance(config_path, Path)
    assert isinstance(port, int)
    assert config_path == tmp_path / "public-profile" / "config.toml"
    assert checked["ready_paths"] == ("/v1/healthz", "/v1/readyz")
    config = tomllib.loads(config_path.read_text(encoding="utf-8"))
    assert config["deployment"] == {"profile": "public-invited"}
    assert config["server"] == {"host": "127.0.0.1", "port": port}
    assert config["registration"]["base_url"] == f"http://127.0.0.1:{port}"
    commands_text = [" ".join(command) for command, _input in commands]
    assert len(commands) == 2
    assert "check-config" in commands_text[0]
    assert "users bootstrap release-admin --password-stdin" in commands_text[1]
    assert commands[1][1] is not None
    assert commands[1][1].endswith("\n")


def test_pip_qualification_runs_public_smoke_only_when_requested(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    invocations: list[object] = []
    run_commands: list[list[str]] = []

    def fake_run(
        command: list[str],
        *,
        env: dict[str, str],
        cwd: Path | None = None,
        input_text: str | None = None,
    ) -> None:
        del env, cwd, input_text
        invocations.append(("run", command))
        run_commands.append(command)

    def fake_local(
        executable: Path, *, prefix: list[str], root: Path, env: dict[str, str]
    ) -> None:
        del prefix, root, env
        invocations.append(("local", executable.name))

    def fake_public(
        executable: Path,
        *,
        prefix: list[str],
        root: Path,
        env: dict[str, str],
        version: str,
    ) -> None:
        del executable, prefix, root, env
        invocations.append(("public", version))

    monkeypatch.setattr(release_wheel, "_run", fake_run)
    monkeypatch.setattr(release_wheel, "_check_config_and_health", fake_local)
    monkeypatch.setattr(release_wheel, "_check_public_profile_and_surface", fake_public)
    result = _pip_qualification(
        tmp_path / "eggpool.whl",
        tmp_path / "pip-public",
        [],
        version=_catalog_version(),
        public_surface_smoke=True,
    )
    assert result == {
        "status": "pass",
        "version_command": "pass",
        "uninstall": "pass",
        "public_surface": "pass",
    }
    assert invocations.index(("local", "eggpool")) < invocations.index(
        ("public", _catalog_version())
    )

    invocations.clear()
    run_commands.clear()
    result = _pip_qualification(
        tmp_path / "eggpool.whl",
        tmp_path / "pip-local",
        [],
        version=_catalog_version(),
        public_surface_smoke=False,
    )
    assert result == {
        "status": "pass",
        "version_command": "pass",
        "uninstall": "pass",
    }
    assert not any(entry[0] == "public" for entry in invocations)

    invocations.clear()
    run_commands.clear()

    def failing_public(
        executable: Path,
        *,
        prefix: list[str],
        root: Path,
        env: dict[str, str],
        version: str,
    ) -> None:
        del executable, prefix, root, env, version
        raise QualificationError("fixture failed")

    monkeypatch.setattr(
        release_wheel, "_check_public_profile_and_surface", failing_public
    )
    with pytest.raises(
        QualificationError, match="public surface qualification failed: fixture failed"
    ):
        _pip_qualification(
            tmp_path / "eggpool.whl",
            tmp_path / "pip-failure",
            [],
            version=_catalog_version(),
            public_surface_smoke=True,
        )
    assert not any("uninstall" in " ".join(command) for command in run_commands)


def test_wheel_qualifier_requires_explicit_version(capsys: object) -> None:
    with pytest.raises(SystemExit) as raised:
        qualify_release_main(["eggpool.whl", "--target-class", "macos-arm64"])
    assert raised.value.code == 2
    captured = capsys.readouterr()  # type: ignore[attr-defined]
    assert "--version" in captured.err
    assert "0.8.0" not in captured.err


def test_every_wheel_job_requires_derived_public_surface_smoke() -> None:
    text = WORKFLOW.read_text(encoding="utf-8")
    summary = validate_workflow_text(text)
    assert summary["status"] == "pass"
    assert len(summary["jobs"]) == 16
    blocks = job_blocks(text)
    for job, target in WHEEL_JOBS:
        block = blocks[job]
        assert "scripts/qualify_release_wheel.py" in block
        assert f"--target-class {target}" in block
        assert "--public-surface-smoke" in block
        assert "--version ${{ needs.validate-release.outputs.version }}" in block


@pytest.mark.parametrize(
    ("target", "job"), [(target, job) for job, target in WHEEL_JOBS]
)
def test_workflow_rejects_missing_public_surface_flag_per_target(
    target: str, job: str
) -> None:
    text = WORKFLOW.read_text(encoding="utf-8")
    needle = (
        f"--target-class {target}\n"
        "          --version ${{ needs.validate-release.outputs.version }}\n"
        "          --public-surface-smoke"
    )
    mutated = text.replace(
        needle,
        f"--target-class {target}\n"
        "          --version ${{ needs.validate-release.outputs.version }}",
        1,
    )
    assert mutated != text
    with pytest.raises(
        WorkflowValidationError,
        match=f"packaged public-surface smoke is missing: {re.escape(target)}",
    ):
        validate_workflow_text(mutated)


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (
            lambda text: text.replace(
                "--target-class linux-x86_64\n"
                "          --version ${{ needs.validate-release.outputs.version }}\n"
                "          --public-surface-smoke",
                "--target-class linux-x86_64\n          --public-surface-smoke",
                1,
            ),
            "wheel qualifier version is not derived: linux-x86_64",
        ),
        (
            lambda text: text.replace(
                "validate_release_identity.py",
                "validate_release_identity_removed.py",
            ),
            "release identity validator is missing",
        ),
        (
            lambda text: text.replace(
                "scripts/qualify_release_wheel.py",
                "scripts/qualify_local_only.py",
                1,
            ),
            "wheel smoke is missing: linux-x86_64",
        ),
        (
            lambda text: text.replace("          --public-surface-smoke\n", "", 1),
            "packaged public-surface smoke is missing: linux-x86_64",
        ),
        (
            lambda text: text.replace(
                "      - run: >-\n"
                "          uv run --no-project --with maturin==1.14.1 python\n"
                "          scripts/qualify_release_wheel.py\n"
                "          dist/release/macos-arm64/eggpool-${{ "
                "needs.validate-release.outputs.version"
                " }}-*.whl\n"
                "          --target-class macos-arm64\n"
                "          --version ${{ needs.validate-release.outputs.version }}\n"
                "          --public-surface-smoke\n",
                "",
                1,
            ),
            "wheel smoke is missing: macos-arm64",
        ),
        (
            lambda text: text.replace(
                "--target-class linux-x86_64\n"
                "          --version ${{ needs.validate-release.outputs.version }}\n"
                "          --public-surface-smoke",
                "--target-class linux-x86_64\n"
                f"          --version {_catalog_version()}\n"
                "          --public-surface-smoke",
                1,
            ),
            "wheel qualifier version is not derived: linux-x86_64",
        ),
        (
            lambda text: text.replace(
                "--target-class linux-aarch64\n"
                "          --version ${{ needs.validate-release.outputs.version }}\n"
                "          --public-surface-smoke",
                "--target-class linux-aarch64\n"
                f"          --version {_catalog_version()}\n"
                "          --public-surface-smoke",
                1,
            ),
            "wheel qualifier version is not derived: linux-aarch64",
        ),
        (
            lambda text: text.replace(
                "--target-class macos-arm64\n"
                "          --version ${{ needs.validate-release.outputs.version }}\n"
                "          --public-surface-smoke",
                "--target-class macos-arm64\n"
                f"          --version {_catalog_version()}\n"
                "          --public-surface-smoke",
                1,
            ),
            "wheel qualifier version is not derived: macos-arm64",
        ),
    ],
)
def test_workflow_rejects_public_surface_gate_mutations(
    mutation: object, message: str
) -> None:
    text = WORKFLOW.read_text(encoding="utf-8")
    mutated = mutation(text)  # type: ignore[operator]
    assert mutated != text
    with pytest.raises(WorkflowValidationError, match=message):
        validate_workflow_text(mutated)


def test_catalog_candidate_version_is_the_workflow_version_authority() -> None:
    catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
    authority = catalog["version_authority"]
    assert authority["publication_status"] == "candidate"
    assert re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", authority["native_release_version"])
