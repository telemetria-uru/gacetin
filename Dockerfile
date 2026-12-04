# Una sola imagen con los cinco servicios y las herramientas; cada contenedor elige su binario con `command`.
FROM rust:1.95-slim AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY proto proto
COPY crates crates
COPY servicios servicios
COPY herramientas herramientas
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/app/target \
    cargo build --release --workspace && \
    mkdir -p /out && cp target/release/lectores target/release/fuentes target/release/ediciones \
      target/release/imagenes target/release/pasarela target/release/carga target/release/migrar-sqlite /out/

# Typst compone la edición en PDF (binario estático oficial, según la arquitectura)
FROM debian:trixie-slim AS typst
ARG TYPST_VERSION=0.14.0
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl xz-utils
RUN ARCH=$([ "$TARGETARCH" = "arm64" ] && echo aarch64 || echo x86_64) && \
    curl -fsSL "https://github.com/typst/typst/releases/download/v${TYPST_VERSION}/typst-${ARCH}-unknown-linux-musl.tar.xz" \
    | tar -xJ -C /usr/local/bin --strip-components=1 "typst-${ARCH}-unknown-linux-musl/typst"

FROM debian:trixie-slim
# fonts-inter: tema digital; fonts-noto-cjk: japonés y chino (PDF)
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl fonts-inter fonts-noto-cjk && rm -rf /var/lib/apt/lists/*
COPY --from=typst /usr/local/bin/typst /usr/local/bin/typst
COPY --from=build /out/ /usr/local/bin/
ENV LOG_JSON=1 IMG_CACHE=/cache/img
VOLUME /cache
