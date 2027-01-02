FROM gcr.io/distroless/static:nonroot@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
ENV SOURCE=https://example.com/tool
ADD $SOURCE /tool
ENV SOURCE=local
