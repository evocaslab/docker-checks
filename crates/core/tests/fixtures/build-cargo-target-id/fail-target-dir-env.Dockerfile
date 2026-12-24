FROM debian:trixie-slim@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa AS build
ENV CARGO_TARGET_DIR=/cache/out
RUN --mount=type=cache,target=/cache/out,sharing=locked cargo build
