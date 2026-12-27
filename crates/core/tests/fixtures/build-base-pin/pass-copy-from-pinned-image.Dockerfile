FROM gcr.io/distroless/static:nonroot@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
COPY --from=ghcr.io/astral-sh/uv:0.9@sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc /uv /uv
