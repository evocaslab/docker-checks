# Why docker-checks

## The problem

A team keeps the same Dockerfile rules in several repositories. A script copied into each drifts, and its findings
come in a different shape than those of `docker build --check` and hadolint, so three reports are read.

## What it does differently

- **Its own rules are few and about results**: what ends up in the runtime image, and whether a rebuild reuses work.
- **It does not replace** BuildKit's checks or hadolint. It runs them and shows their findings beside its own.
- **A check that did not run never looks like a pass.**

## Why not the existing tools

- hadolint and BuildKit have no rule for a missing dependency cache mount or for the runtime stage policy used here.
  Custom rules in them mean a Haskell fork or no option at all.
- Other Dockerfile linters exist; this one stays small enough to read in one sitting and permissively licensed.

## Why its own parser

Checked before writing one: `parse-dockerfile` 0.1.9 stops at `RUN python3 <<EOF`, at `RUN cat <<EOF > file` and at
two heredocs on one line, and `dockerfile-parser` 0.9.0 has no heredocs. The rules need instructions, continuations,
comments and heredoc bodies, which is a few hundred lines. Replace it when a maintained crate reads heredocs.
