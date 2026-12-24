FROM debian:trixie-slim@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa AS build
RUN rm -f /etc/apt/apt.conf.d/docker-clean
FROM build
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked apt-get install -y git
