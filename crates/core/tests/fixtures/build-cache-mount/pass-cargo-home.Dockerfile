FROM debian:trixie-slim@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa AS build
ENV CARGO_HOME=/c
RUN --mount=type=cache,target=${CARGO_HOME}/registry cargo fetch
