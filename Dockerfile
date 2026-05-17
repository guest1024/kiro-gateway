# Kiro Gateway - static musl build for a tiny image
# Stage 1: build a fully static binary on Alpine (musl libc)
FROM rust:1.75-alpine AS builder

RUN apk add --no-cache build-base pkgconfig

WORKDIR /build

# Pre-build dependencies for cargo cache reuse
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && \
    cargo build --release && rm -rf src target/release/deps/kiro_gateway*

COPY src ./src
RUN touch src/main.rs && cargo build --release && \
    strip target/release/kiro-gateway

# Stage 2: minimal runtime — Alpine with just curl (for HEALTHCHECK), CA bundle, tini
FROM alpine:3.19

RUN apk add --no-cache ca-certificates curl tini && \
    addgroup -S kiro && adduser -S kiro -G kiro -h /app

WORKDIR /app
RUN mkdir -p debug_logs && chown -R kiro:kiro /app

COPY --from=builder /build/target/release/kiro-gateway /usr/local/bin/kiro-gateway

USER kiro

EXPOSE 8000

HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD curl -sf http://localhost:8000/health || exit 1

ENTRYPOINT ["/sbin/tini", "--"]
CMD ["kiro-gateway"]
