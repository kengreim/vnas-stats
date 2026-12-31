FROM lukemathwalker/cargo-chef:latest-rust-1 AS chef
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json --bin pilot_fetcher

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json

# Build dependencies - this is the caching Docker layer!
RUN cargo chef cook --release --recipe-path recipe.json --bin pilot_fetcher

# Build application
COPY . .
RUN cargo build --locked --release -p pilot_fetcher

FROM debian:trixie-slim AS runtime
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3t64 wget \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o nobody -g nogroup -m 0700 /var/lib/vnas-pilots
COPY --from=builder /app/target/release/pilot_fetcher /usr/local/bin/
ENV RUST_LOG=pilot_fetcher=info,shared=info
USER nobody
HEALTHCHECK --interval=15s --timeout=5s --start-period=45s --retries=4 \
    CMD wget -qO- http://127.0.0.1:3000/health || exit 1
ENTRYPOINT ["/usr/local/bin/pilot_fetcher"]
