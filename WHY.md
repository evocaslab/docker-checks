# Why docker-checks

## The problem

A team keeps the same Dockerfile rules in several repositories. A script copied into each drifts, and its findings
come in a different shape than those of `docker build --check` and hadolint, so three reports are read.

## What it does differently

- **Its own rules are few and about results**: what ends up in the runtime image, and whether a rebuild reuses work.
- **It does not replace** BuildKit's checks or hadolint. It runs them and shows their findings beside its own.
- **A check that did not run never looks like a pass.**

## Why not the existing tools

- hadolint and BuildKit have no rule for a missing dependency cache mount, and cover only parts of the runtime stage
  policy used here. Custom rules in them mean a Haskell fork or no option at all.
- Other Dockerfile linters exist; this one stays small enough to read in one sitting and permissively licensed.

## Compared with

Checked on 2026-12-31.

| Alternative | Best at | Pick it instead when |
| --- | --- | --- |
| [hadolint](https://github.com/hadolint/hadolint) | Many Dockerfile rules, ShellCheck on `RUN`, SARIF and other report formats | Dockerfile and shell lint is all you need |
| [`docker build --check`](https://docs.docker.com/build/checks/) | BuildKit's own checks, shown in the pull request diff by Docker's GitHub Actions | Its built-in checks are enough and you already build with Buildx |
| [Trivy](https://github.com/aquasecurity/trivy) | Vulnerabilities, secrets and misconfigurations in images and repositories, Dockerfiles included | You want one security scanner; it lists no built-in Compose checks |
| [Checkov](https://github.com/bridgecrewio/checkov) | Policy checks across Terraform, Kubernetes, Dockerfile and many more | Your team already writes its policies there; it lists no Compose framework |
| [DCLint](https://github.com/zavoloklom/docker-compose-linter) | Compose style, order and port rules, many with auto-fix | You lint and format Compose files one by one |
| [Dockle](https://github.com/goodwithtech/dockle) | CIS Benchmark and security checks of a built image | You want to check the image itself, not the files that make it |

## When not to use it

- You only need what one tool above already reports.
- You look for vulnerabilities, or want the built image checked: nothing is built here.

## Why its own parser

Checked before writing one: `parse-dockerfile` 0.1.9 stops at `RUN python3 <<EOF`, at `RUN cat <<EOF > file` and at
two heredocs on one line, and `dockerfile-parser` 0.9.0 has no heredocs. The rules need instructions, continuations,
comments and heredoc bodies, which is a few hundred lines. Replace it when a maintained crate reads heredocs.

## Sources

Opened on 2026-12-31: the READMEs of [hadolint](https://github.com/hadolint/hadolint),
[Trivy](https://github.com/aquasecurity/trivy), [Checkov](https://github.com/bridgecrewio/checkov),
[DCLint](https://github.com/zavoloklom/docker-compose-linter) and [Dockle](https://github.com/goodwithtech/dockle);
[DCLint's rules](https://github.com/zavoloklom/docker-compose-linter/blob/main/docs/rules.md);
[Trivy's configuration coverage](https://github.com/aquasecurity/trivy/blob/main/docs/guide/coverage/iac/index.md);
[Docker build checks](https://docs.docker.com/build/checks/). Only these were compared; other tools exist.
