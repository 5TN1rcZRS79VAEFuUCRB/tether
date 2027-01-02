# Build from the repository root:
#   docker build -f server/Dockerfile -t tether-server .
FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN cargo build --release -p tether-server

FROM debian:trixie-slim
LABEL org.opencontainers.image.source=https://github.com/5TN1rcZRS79VAEFuUCRB/tether
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data tether && mkdir /data && chown tether /data
COPY --from=build /src/target/release/tether-server /usr/local/bin/tether-server
# Where its tether.toml is, so that commands for it need no --config.
WORKDIR /etc/tether
USER tether
VOLUME /data
EXPOSE 8095
ENTRYPOINT ["tether-server"]
CMD ["serve"]
