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

## Result

Built 2026-12-24. `docker compose up` starts Hallkeep from nothing and prints its link. A real Grafana signs people in with it, and the OpenID Foundation's suite passes both plans.

**The plans,** release v5.3.6 of the suite, run with `conformance/run` in two minutes

| Plan | Passed | Passed with a warning | A picture to look at | Not run by the suite | Failed |
|---|---|---|---|---|---|
| Config | 1 of 1 | 0 | 0 | 0 | 0 |
| Basic | 25 of 35 | 1 | 4 | 5 | 0 |

`conformance/expected.json` names all 36, and each of the ten that is not a plain pass has its reason there. The warning: the scope `profile` can stand for 14 claims, and Hallkeep knows only the name. Not run: the scopes address and phone (three modules), request objects, and refresh tokens, which ticket 11 adds.

**Measured** with `scripts/measure`, a release build for arm64 with the console in it, in Docker on an M3 Ultra Mac that other work kept busy (load 13 to 17 on 28 cores)

| | First | Second | Third |
|---|---|---|---|
| Image, unpacked | 60.5 MB | the same | the same |
| From `docker compose up` to the link, image built and Postgres fetched | 5.1 s | 4.1 s | 3.1 s |
| Memory when idle | 12.4 MB | 14.4 MB | 14.4 MB |
| Memory after 1,000 sign-ins to an app, each with a passkey | 12.8 MB | 12.1 MB | 11.7 MB |
| Of that, what is not the program's own file: idle, then after | 3.7, 5.3 MB | 3.6, 5.7 MB | 3.7, 5.2 MB |

Packed, the image is 20 MB. The console adds 1.1 MB to it. All memory is the program's alone, without Postgres. It can get smaller because the kernel takes back pages of the program's file that it can read again. On a day when the Mac was at load 36, the link took up to 31 s.

**For the tickets that build on it**

| Ticket | What it needs to know |
|---|---|
| 11 | `oidcc-refresh-token` becomes `"PASSED"` in `expected.json`: the runner fails on whatever is not as it says there, better or worse. The logout plans go into `PLANS` in `conformance/run.ts`, and their modules into `expected.json` |
| 13 | Until an address can be verified, apps get no `email`, and Grafana lets nobody in without one. The example has a stand-in, and the conformance run verifies the address in the database. Both can go then |
| 35 | Grafana reads the ID token first and takes a role from it even when the groups are only at userinfo, so it needs `--groups-in-id-token`. It refuses a sign-in that would make its last admin a viewer |
| 52 | `scripts/measure` is a start |

**What they found in our code:** nothing that is wrong. All 36 modules came out as they do now at the first run. To know that the runner would notice, the nonce was left out of the ID token and `prompt=login` was passed over: the suite failed both.

Run again with 05, 06 and 21 as they are on `main`, all 36 came out the same.

**Decided here**

- *CI* runs the image and Grafana on amd64 and arm64 with every change, and the suite when something changes that an app can notice. All three passed there, the suite in six minutes with its build.
- *The base image* is Debian's C library and certificates and nothing else (distroless), so that what the tests run on is close to what runs.
- *The console* is built in a stage of its own, and `HALLKEEP_CONSOLE=required` makes an image without it an error. So a change to `console/` alone builds the image in CI too (`containers.yml`).
- *`hallkeep key-ring new --if-missing`,* because `compose.yaml` starts the same way each time and the image has no shell to look whether there is a key ring.
- *`hallkeep ready`* asks the server on the same machine whether it is ready, for the health check in `compose.yaml`. It takes the same `HALLKEEP_LISTEN` as `serve`.
- *The suite gets https from a proxy* with certificates of its own making, in a network of its own, as `login.example.com`. So Hallkeep ran behind a proxy for the first time.
- *A picture that the suite asks for* is taken only after it has sent the browser again, and has to show the heading that `expected.json` says. CI keeps the pictures and logs with each run.
- *The comparison* (`conformance/judge.ts`) is strict both ways: a module that is missing or new, another end, a line more or less, or anything else in a line than was looked at fails the run. It has tests of its own in `scripts/check`, without the suite.
- *The Grafana example* is the same Compose project as `compose.yaml`, so it goes on with the Hallkeep that runs already. It asks Grafana to check the ID token's signature, and switches off every other way into it.

**Changed outside this ticket's files**

- `crates/hallkeep`: `--if-missing` and `hallkeep ready`, each with a test. Both files are among those that `scripts/mutants` breaks, and nothing in them survives.
- `scripts/check`: the tests of the comparison.
- `tests/browser`: the device with a passkey is in `device.ts`, and Grafana's test is here.
- `README.md`, `CLAUDE.md`: how to start it with Docker and keep a copy of its key ring, and the two judges.

**Left**

- Putting back a key ring takes a long line in `README.md`, because nothing in Hallkeep's image can write a file that it is given. A command for it would be shorter.
- The pictures are held against a heading by the runner. Nobody but the builder has looked at them.
- Not checked: Windows, Podman, Docker's older Compose (before 2.24).
