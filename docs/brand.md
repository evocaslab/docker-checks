# Name and look

The working name is **docker-checks**: what it does, in two words. It is not final.
The source of truth for the words and the colour is [brand/brand.yaml](../brand/brand.yaml).

Tagline: One report: Dockerfile rules, BuildKit checks and hadolint.

The logo is the letters DC on a burnt orange circle, and the letter D alone in a browser tab. Nobody drew it by hand:
[brandforge](https://github.com/evocaslab/brandforge) makes it, the wordmark, the icons and the colour tokens in
[brand/generated/](../brand/generated/) from the `mark:` line of `brand.yaml`. The colour stays away from the blue of
Docker's own logo on purpose.

To change the look, edit `brand.yaml`, run `brandforge build .`, and copy `favicon.svg` and `favicon.ico` from
`brand/generated/` to `docs/site/`. This needs a brandforge that knows `mark:`, which no release does yet, so CI
only checks that the two copies are the same files, not the kit. Who may use the logo: [TRADEMARKS.md](../TRADEMARKS.md).
