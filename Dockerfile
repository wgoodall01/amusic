# The web app: static files
# Keep the version the same as in mise.toml.
FROM --platform=$BUILDPLATFORM oven/bun:1.5.0-alpine AS web
WORKDIR /src
COPY package.json bun.lock ./
COPY pkg/web/package.json pkg/web/
RUN bun install --frozen-lockfile
COPY pkg/web pkg/web
# Its public folder has links to these
COPY assets assets
RUN cd pkg/web && bun run build

# The API server and the init: static binaries, because Alpine's Rust links musl statically.
# Keep the version the same as in rust-toolchain.toml.
FROM rust:1.94.1-alpine AS api
ARG TARGETARCH
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY pkg/api pkg/api
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=amusic-target-$TARGETARCH \
    cargo build --release --locked --bin server --bin container_init \
    && mkdir /out && cp target/release/server target/release/container_init /out/

# Caddy's image lets the binary bind low ports, which needs a privilege we don't want. cp drops it.
FROM caddy:2.11.9-alpine AS caddy
RUN cp /usr/bin/caddy /caddy

FROM alpine:3.23
# The API server runs ffmpeg and ffprobe
RUN apk add --no-cache ffmpeg
USER 65532:65532
# Links the published image to this repo
LABEL org.opencontainers.image.source=https://github.com/wgoodall01/amusic
COPY --from=caddy /caddy /bin/caddy
COPY --from=api /out/ /bin/
COPY --from=web /src/pkg/web/dist/client /srv
COPY Caddyfile /etc/caddy/Caddyfile

# The host mounts folders at /data/app and /data/media. Neither exists in the image, so that forgetting
# /data/app is an error, instead of quietly writing a library that goes away with the container.

EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=6s --start-period=10s --start-interval=1s \
    CMD ["/bin/container_init", "healthcheck"]
ENTRYPOINT ["/bin/container_init"]
