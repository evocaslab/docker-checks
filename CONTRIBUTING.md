# Contributing

Open an [issue](https://github.com/evocaslab/docker-checks/issues) before a larger change. A rule needs a passing and a failing fixture in
`crates/core/tests/fixtures/<rule id>/`. Run `just q-check` before a pull request.

Every commit of an outside contribution carries a `Signed-off-by` line (`git commit -s`): with it you certify the
[Developer Certificate of Origin 1.1](https://developercertificate.org/). There is no contributor agreement. Say in
the pull request if an AI tool wrote part of the change; you must understand and be able to explain all of it. A
vulnerability goes through the [security policy](https://github.com/evocaslab/.github/blob/main/SECURITY.md), not an
issue.

Do not copy rules or code from GPL or AGPL linters into this repository.
