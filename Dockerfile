# syntax=docker/dockerfile:1
FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY static ./static
RUN mkdir -p src && printf 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src
COPY src ./src
RUN touch src/main.rs && cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ffmpeg ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/kuaenigma-rs /usr/local/bin/kuaenigma-rs
COPY static /app/static
WORKDIR /app
ENV KUA_HOST=0.0.0.0 \
    KUA_PORT=8790 \
    KUA_DATA_DIR=/data \
    KUA_STATIC_DIR=/app/static \
    RUST_LOG=info
EXPOSE 8790
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${KUA_PORT}/api/health" || exit 1
VOLUME ["/data"]
CMD ["kuaenigma-rs"]
