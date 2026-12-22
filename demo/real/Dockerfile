# Demo image: the Rattle toolchain plus everything needed to build the
# real end-to-end demo (cargo-rattle, Rust, and the checks generator).
#
# The base image carries the rattleup prebuilt toolchain at /opt/rattle,
# built from upstream commit 3237c1496 (see mikamika06/rattleup).
#
# The `latest` tag is the slim image: compiler plus prebuilt standard
# library, but no recorded proofs, so proving a crate fails. The `full`
# tag has the recorded proofs. This build takes the complete toolchain
# from the full image and keeps the slim image's cached layers for
# everything else.
FROM ghcr.io/nwnuyhs/rattle:full AS full
FROM ghcr.io/nwnuyhs/rattle:latest

COPY --from=full /opt/rattle /opt/rattle

# Build tools and Rust, for cargo-rattle and the demo client.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl git build-essential zstd \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:${PATH}
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable

# cargo-rattle: the proven path from Rattle source to a shared object
# plus Rust bindings.
RUN git clone --depth 1 https://github.com/cB-Sigma/cargo-rattle /opt/cargo-rattle \
    && cargo build --release --manifest-path /opt/cargo-rattle/Cargo.toml
ENV PATH=/opt/cargo-rattle/target/release:${PATH}

# The image ships the rattleup toolchain at /opt/rattle.
ENV RATTLE_HOME=/opt/rattle

WORKDIR /work
CMD ["sh"]