# 07. A container, a real Grafana, and the OpenID suite

**Outcome:** the first proof from outside: a program we did not write signs in, and a judge we did not write passes us.

**Read:** `docs/research/proving-it.md` section 1.

**Owns:** `Dockerfile`, `compose.yaml`, `conformance/`, `examples/`, their CI jobs.

## Build

- **Image:** multi-stage, amd64 and arm64, small base without a shell, not root, read-only file system, dependencies cached apart from our code. Built in CI, not published.
- **`compose.yaml`** at the root: Postgres and Hallkeep, up with one command on `http://localhost`, printing the setup link. Nothing to edit first.
- **`examples/grafana`:** a compose file that adds Grafana set up for OIDC, and a script that uses only the public command to add the app and give access. A browser test: set up, passkey, add Grafana, sign in to it, be shown as the right person with the right role; then remove access and be refused.
- **`conformance/`:** the OpenID suite's published images, pinned; a runner that sets up the plans Config and Basic, drives our pages (the suite's own browser, or Playwright where a passkey is needed), and prints a table. Failures expected are in a file with a reason each. Runs in CI on changes to `oidc` or `signin`, and by hand with one command.
- Measure and write in the Result: image size, memory idle and after 1,000 sign-ins, time from `compose up` to the setup link.

## Done when

Both plans pass with no unexplained failure or warning, the Grafana test passes in CI, and the numbers are in the Result.

Fix what these find, in whichever crate it is, and add a refusal row or test for each.
