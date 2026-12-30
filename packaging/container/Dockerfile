# EggPool OCI image definition.
#
# This image is a thin packaging of the exact validated raw Linux release
# executable supplied by the build context as `eggpool`. The release workflow
# stages that file after verifying its SHA-256 against the aggregate release
# manifest; this Dockerfile never compiles, downloads, or configures anything.
#
# Build context layout (prepared by scripts/prepare_container_context.py):
#   eggpool      exact raw release executable (mode 0755 on copy)
#   data/.keep   empty seed for the writable /var/lib/eggpool volume
#
# The image contains no shell, package manager, configuration file, database,
# credential, or default state. Configuration is mounted read-only at
# /etc/eggpool/config.toml and all writable runtime state belongs under
# /var/lib/eggpool. The default command is the existing foreground path
# (`serve --verbose`); one-off init/bootstrap commands override it with the
# same binary as ENTRYPOINT.
FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f

ARG EGGPOOL_VERSION=dev
ARG EGGPOOL_REVISION=unknown
ARG EGGPOOL_SOURCE=https://github.com/eggstack/eggpool

LABEL org.opencontainers.image.title="EggPool" \
      org.opencontainers.image.description="Self-hosted LLM routing and inference proxy" \
      org.opencontainers.image.version="${EGGPOOL_VERSION}" \
      org.opencontainers.image.revision="${EGGPOOL_REVISION}" \
      org.opencontainers.image.licenses="MIT" \
      org.opencontainers.image.source="${EGGPOOL_SOURCE}"

COPY --chmod=0755 eggpool /usr/local/bin/eggpool
COPY --chown=65532:65532 data /var/lib/eggpool

ENV EGGPOOL_CONFIG=/etc/eggpool/config.toml \
    HOME=/var/lib/eggpool \
    XDG_CONFIG_HOME=/var/lib/eggpool/.config \
    XDG_DATA_HOME=/var/lib/eggpool/.local/share \
    XDG_STATE_HOME=/var/lib/eggpool/.local/state \
    XDG_RUNTIME_DIR=/var/lib/eggpool/run

USER 65532:65532
WORKDIR /var/lib/eggpool
EXPOSE 11300
ENTRYPOINT ["/usr/local/bin/eggpool"]
CMD ["serve", "--verbose"]
