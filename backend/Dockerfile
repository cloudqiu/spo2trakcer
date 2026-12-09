# The stage that compiles the backend.
#
# The build needs the source of the workspace, the migrations it applies, and the
# templates and the styles the pages embed, so all of them are copied in.
FROM rust:1.89-bookworm AS builder

WORKDIR /build
ENV CARGO_TERM_COLOR=never

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

# The dependencies are downloaded before the source is copied, so the layer with
# them is kept when the source changes. A placeholder stands in for the source,
# because the manifest needs a target to be read.
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs \
    && cargo fetch --locked \
    && rm --recursive --force src

COPY src ./src
COPY migrations ./migrations
COPY templates ./templates
COPY static ./static

RUN cargo build --release --locked --bin spo2-tracker-backend

# The stage that runs the backend.
#
# The service speaks HTTPS with its own certificate, so it needs the trust store
# of the system, and the readiness probe needs a client.
FROM debian:bookworm-slim

RUN apt-get --option Acquire::Retries=5 update \
    && apt-get --option Acquire::Retries=5 install --yes --no-install-recommends ca-certificates curl sqlite3 \
    && rm --recursive --force /var/lib/apt/lists/*

# The service writes its database and nothing else, so it runs as its own user.
RUN useradd --system --uid 10001 --create-home --home-dir /home/tracker tracker \
    && mkdir --parents /data \
    && chown tracker:tracker /data

COPY --from=builder /build/target/release/spo2-tracker-backend /usr/local/bin/spo2-tracker-backend

USER tracker
WORKDIR /home/tracker

# The listener binds every address of the container, so the host can publish it.
# The advertised host comes from the environment of the container.
ENV SPO2_BIND_ADDRESS=0.0.0.0:8443 \
    SPO2_PORT=8443 \
    SPO2_DATABASE_PATH=/data/spo2-tracker.sqlite3 \
    SPO2_LOG_FILTER=info

EXPOSE 8443

# The certificate of the service is its own, so the probe accepts it.
HEALTHCHECK --interval=10s --timeout=5s --start-period=15s --retries=5 \
    CMD curl --fail --silent --show-error --insecure "https://127.0.0.1:${SPO2_PORT:-8443}/ready" || exit 1

ENTRYPOINT ["/usr/local/bin/spo2-tracker-backend"]
