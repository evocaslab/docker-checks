FROM debian:trixie-slim@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa AS build
# build-cache: one image only
RUN --mount=type=cache,target=/src/target,sharing=locked cargo build
