# syntax=mirror.gcr.io/docker/dockerfile:1

# Pinned runtime-assets source (Scryfall metadata/snapshot/vocabulary under /opt/spellwake/runtime).
# Can be overridden via --build-arg RUNTIME_ASSETS_IMAGE=... once extracted to a dedicated image.
ARG RUNTIME_ASSETS_IMAGE=registry.fly.io/spellwake-api@sha256:82454d59587cd41fda8af998c264a6c04eabaa2e259bd34ff35827016f47356b

FROM ${RUNTIME_ASSETS_IMAGE} AS runtime-assets

# Empty placeholder context overridden in CI with --build-context prebuilt-release=<dir>.
FROM scratch AS prebuilt-release

# Shared minimal runtime base matching GitHub Actions ubuntu-24.04 glibc ABI.
# Compatible with both CI-built ubuntu-24.04 binaries (glibc 2.39) and local Bookworm builds (glibc 2.36).
# Pulled via mirror.gcr.io with the pinned digest to avoid Docker Hub anonymous pull limits on CI runners.
FROM mirror.gcr.io/library/ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391 AS runtime-base
RUN apt-get update \
  && apt-get install -y --no-install-recommends ca-certificates curl libjemalloc2 \
  && ln -sf "/usr/lib/$(uname -m)-linux-gnu/libjemalloc.so.2" /usr/lib/libjemalloc.so.2 \
  && test -f /usr/lib/libjemalloc.so.2 \
  && curl -fsSL "https://registry.npmjs.org/@openai/codex/-/codex-0.171.0-linux-x64.tgz" -o /tmp/codex.tgz \
  && echo "97ae8d664420764d82de96dc7d42c3cf8db2114079f3531503a23e638dd6a78388a84cbbdc709d999d064e37801d8db272e1f8374d1df55b0baf04f58f1b214f  /tmp/codex.tgz" | sha512sum -c - \
  && mkdir -p /opt/spellwake-codex /opt/spellwake-agy /opt/spellwake/runtime \
  && tar -xzf /tmp/codex.tgz -C /opt/spellwake-codex \
  && rm -f /tmp/codex.tgz \
  && curl -fsSL "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.6.3-6436761342181376/linux-x64/cli_linux_x64.tar.gz" -o /tmp/agy.tar.gz \
  && echo "f54007ef7aaafea36535459780c4450f86bf37c402503a87d880363645400eab63fda19fcf2deb55e451bbf901968ece1590e648a91e43be3ac072314ce1104f  /tmp/agy.tar.gz" | sha512sum -c - \
  && tar -xzf /tmp/agy.tar.gz -C /opt/spellwake-agy antigravity \
  && mv /opt/spellwake-agy/antigravity /opt/spellwake-agy/agy \
  && chmod 755 /opt/spellwake-agy/agy \
  && rm -f /tmp/agy.tar.gz \
  && chown -R 65532:65532 /opt/spellwake \
  && apt-get purge -y --auto-remove curl \
  && rm -rf /var/lib/apt/lists/*
LABEL org.opencontainers.image.source="https://github.com/Spellwake/spellwake"
USER 65532:65532
ENV SPELLWAKE_DYNAMIC_COMMANDER_REFRESH=1 \
    LD_PRELOAD=/usr/lib/libjemalloc.so.2 \
    MALLOC_CONF=background_thread:true,dirty_decay_ms:5000,muzzy_decay_ms:5000,narenas:4
EXPOSE 8080
CMD ["/opt/spellwake/application_api"]

# CI PR and branch container smoke-test target (requires zero private registry auth).
# Usage: docker buildx build --file services/application/Dockerfile --target prebuilt-smoke \
#          --build-context prebuilt-release=<bundle-dir> --load -t spellwake-api:smoke .
FROM runtime-base AS prebuilt-smoke
COPY --from=prebuilt-release / /opt/spellwake

# CI production and staging release image (prebuilt CI binary + private /opt/spellwake/runtime).
# Usage: docker buildx build --file services/application/Dockerfile --target prebuilt \
#          --build-context prebuilt-release=<bundle-dir> --push -t registry.fly.io/spellwake-api:<tag> .
FROM prebuilt-smoke AS prebuilt
COPY --from=runtime-assets --chown=65532:65532 /opt/spellwake/runtime /opt/spellwake/runtime

# Standalone source-build fallback (local Linux builds via `bun run local:build:linux`
# or emergency manual builds). Production deploys should always use CI's `prebuilt` target.
FROM rust:1.99.1-bookworm@sha256:4715c3ad743951a3cea90e8b432f2a17e0ef5f3f3c3abf75108879e783b396f0 AS build
WORKDIR /source
COPY Cargo.toml rust-toolchain.toml ./
COPY src-tauri/tauri.conf.json ./src-tauri/
COPY crates/contracts ./crates/contracts
COPY crates/engine ./crates/engine
COPY crates/oracle_compiler ./crates/oracle_compiler
COPY crates/card_programs ./crates/card_programs
COPY crates/content ./crates/content
COPY tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json ./tests/domains/rules-engine/benchmarks/reported-cards/
COPY services/application/Cargo.toml services/application/Cargo.lock services/application/build.rs ./services/application/
COPY services/application/build_support ./services/application/build_support
COPY services/application/src ./services/application/src
ARG CARGO_BUILD_JOBS=2
ARG RELEASE_CODEGEN_UNITS=4
ARG APPLICATION_OPT_LEVEL=2
ENV CARGO_TARGET_DIR=/target \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${RELEASE_CODEGEN_UNITS} \
    CARGO_PROFILE_RELEASE_DEBUG=0
RUN --mount=type=cache,id=spellwake-cargo-reg,target=/usr/local/cargo/registry \
    --mount=type=cache,id=spellwake-cargo-target,target=/target \
    cargo build -j "${CARGO_BUILD_JOBS}" --locked --release --manifest-path services/application/Cargo.toml \
      --bin application_api \
      --config 'profile.release.opt-level=2' \
      --config "profile.release.package.spellwake-application.opt-level=${APPLICATION_OPT_LEVEL}" \
      --config 'profile.release.package."spellwake-oracle-compiler".opt-level=0' \
      --config 'profile.release.package."spellwake-card-programs".opt-level=0' \
  && install -d /release \
  && install -m 755 /target/release/application_api /release/ \
  && install -m 644 "$(ls -t /target/release/build/spellwake-application-*/out/native-runtime-inputs.json | head -n 1)" /release/native-runtime-inputs.json \
  && (cd /release && sha256sum application_api > SHA256SUMS)

FROM scratch AS local-binaries
COPY --from=build /release/ /

# Default target for standalone `docker build -f services/application/Dockerfile .`.
FROM runtime-base AS runtime
COPY --from=build /release /opt/spellwake
COPY --from=runtime-assets --chown=65532:65532 /opt/spellwake/runtime /opt/spellwake/runtime
