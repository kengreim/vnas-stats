FROM rust:1-trixie AS builder
WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --locked --release -p unwrapped_processor && \
    cp target/release/unwrapped_processor /usr/local/bin/

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3t64 tini \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /usr/local/bin/unwrapped_processor /usr/local/bin/
USER nobody
# Coolify executes the generator separately inside this running container.
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["sleep", "infinity"]
