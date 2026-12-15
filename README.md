# daemon-watch (`dw`)

[Quick start](#get-started) · [TUI keys](#tui-keys) · [Example YAML](examples/demo/dw.yaml) · [Changelog](CHANGELOG.md) · [简体中文](docs/USAGE.md)

**Restart the API and worker. Keep the database running.**

`dw` is a single Rust binary for supervising services on Linux and macOS. It can launch foreground processes, adopt a daemon through its existing scripts, and show both in one terminal. Preview which services a restart will touch before you run it.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/dw-tui.png">
  <img src="docs/assets/dw-tui.gif" width="100%" alt="The dw demo shows db, api and worker alive. The operator pauses API logs, inspects CPU and memory, then switches to the database file log.">
</picture>

*The recording shows the 1.3.x layout and the [three-service demo](examples/demo/dw.yaml). New sessions now open on Detail. Press `←` for logs, `f` to pause them, and `j` / `k` to change services. [Still image](docs/assets/dw-tui.png)*

<a id="core-idea"></a>

- **Keep your launch scripts.** A PID file or an inspection command identifies the running daemon. If identity is uncertain, `dw` reports `unknown` and blocks a duplicate launch.
- **Trace a failure.** See process state, health checks, retry counts and the reason recovery stopped. Read stdout, stderr, file logs and manager events in the same UI.
- **Leave the terminal.** The manager keeps supervising services after you press `q`. Reconnect later or query `dw status --format json` from a script.

<a id="get-started"></a>

## Quick start

### 1. Build and check the demo

Use a fresh shell with Rust 1.89 or newer, Cargo and a system C toolchain. The demo also uses `/bin/sh` and `/usr/bin/python3`. If you [downloaded the source](https://github.com/rangechow/daemon-watch/archive/refs/heads/main.zip), start at the build command in the repository root.

```sh
git clone https://github.com/rangechow/daemon-watch.git
cd daemon-watch
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
dw --version
dw config validate -f examples/demo/dw.yaml
dw instances list
```

Look for `valid: project demo (3 services)`. Validation reads the YAML without starting services. The built executable is `target/release/dw` and runs without Rust.

> [!IMPORTANT]
> Only one `dw` manager can run per machine or independent container, across all users and deployment roots. If a manager is already running or the lock is held, use another machine or container for the demo.

### 2. Start three services

Stay in the repository root. Copy just the config and scripts so the demo gets its own PID files, logs and manager state.

```sh
DEMO_DIR=$(mktemp -d /tmp/dw-demo.XXXXXX)
mkdir "$DEMO_DIR/project"
cp -R examples/demo/dw.yaml examples/demo/admin "$DEMO_DIR/project/"
export DW_ROOT="$DEMO_DIR/deploy"
export DEMO_STATE_DIR="$DEMO_DIR/project/run"

dw deployment init
dw start -f "$DEMO_DIR/project/dw.yaml"
dw wait -s db,api,worker --condition alive --timeout 30s
dw status
```

The demo starts a simulated database, then the API, then the worker. `dw wait` checks process liveness. Application readiness needs its own probe.

```text
db: satisfied (liveness alive)
api: satisfied (liveness alive)
worker: satisfied (liveness alive)
```

### 3. Watch logs and check resource use

```sh
dw tui --read-only
```

1. Select **db** with `↑` / `↓`, then press `←` to open Logs. Its `main` log follows the file `run/db.log`. Watch for `db tick`.
2. Select **api**. Each `api tick` comes from stdout. Press `f` to pause, wait a few seconds, then press `f` again to catch up.
3. Press `v` for process details. CPU needs two samples, about five seconds apart. Press `q` to disconnect, then run `dw status` and compare the PIDs.

<a id="control-and-visibility-in-one-place"></a>

### 4. Preview a restart

```sh
dw service deps
dw service plan restart -s @backend
```

The [demo YAML](examples/demo/dw.yaml) groups `api` and `worker` under `@backend`. The preview leaves all three services running. Look for two fields in the plan.

| Field | What it tells you |
| --- | --- |
| `targets` | `api` and `worker` will restart. |
| `out_of_scope_dependencies` | `api` needs `db` to be alive. The database stays up. |

To try the restart on **your running demo**, check the targets above and run the following. `--yes` confirms the operation and `--wait` waits for its result.

```sh
dw service restart -s @backend --project demo --yes --wait
dw status
```

Compare the PIDs again. The API and worker now have new PIDs. The database keeps its original PID. Try [more shell commands](#working-from-the-shell) while the demo is running, or finish here.

### 5. Stop the demo

```sh
dw manager shutdown --project demo --stop-daemons db --wait
dw instances list
unset DW_ROOT DEMO_STATE_DIR
```

The manager stops foreground services automatically. Naming `db` also stops the daemon. `--project demo` checks the project before shutdown. The files remain in `$DEMO_DIR` for inspection.

## TUI keys

Run `dw tui` for controls or `dw tui --read-only` to inspect. Press `?` for the full key list or `A` for the client version.

The top row shows shortcuts for the service table. The box below it shows project and session details, how many included services are alive, and the number of active operations. The bottom row follows the current panel as you switch between Logs, Detail and Config.

In the demo, the `GROUP` column shows `@backend` for `api` and `worker`, and `-` for `db`. A suffix such as `+1` counts additional groups. Press `Enter` for the full list or press `g` and type `@backend` to filter the table.

| Goal | Keys |
| --- | --- |
| Pick services | `↑` / `↓` or `k` / `j` to move, `Space` to mark, `g` to filter |
| See the rest of a line marked `…` | `w` toggles wrapping. `PgUp` pauses following. Page with `PgUp` / `PgDn`, even within one record. Press `f` to resume. Use `+` / `-` to resize the panel. |
| Find text | In Logs or Config, type `/error` and press `Enter`. Use `n` for the next match and `N` for the previous one. `Esc` clears the search. Config searches names in the current directory or text in the open file. |
| Choose from a list | Press lowercase `l` in Logs or Config. Use `↑` / `↓` or `j` / `k` to select an item, `Enter` to open it, and `Esc` or `l` to cancel. |
| Browse logs | `Tab` cycles sources. Search highlights matching text and keeps all surrounding records visible. Jumping to a match pauses following. Press `Esc` to clear highlights in place or `f` to resume following. |
| Inspect a service | From the default Detail panel, press `←` for Logs or `→` for Config when the service [declares files](docs/USAGE.md#在-tui-查看服务配置文件). `v` toggles Logs and Detail. `Enter` or `d` opens a detail popup. |
| Browse configuration | Config previews the first file. `↑` / `↓` still select services. Use `Tab` to cycle files and `PgUp` / `PgDn` to scroll. In the list, use `Backspace` for the parent directory and `Tab` to switch sources. |
| Manage work | `m` shows available operations, `a` opens maintenance actions, `o` shows results. Review targets before pressing `y`. |
| Use an interactive tool | `t` starts a declared tool, `T` attaches to one. Press Ctrl-A, then Esc to detach. |
| Leave and return | `Esc` closes popups. `q` disconnects. Find a retained session with `dw session list` and resume with `dw tui --session <ID>`. |

The first column in Logs, `dw logs` and `dw events` shows when the manager received the record, in the viewer's local time zone. Service timestamps stay as written. JSON retains `ts_ms` in Unix milliseconds.

## Working from the shell

These examples use the running demo from step 2. Run them before shutdown.

| Task | Command |
| --- | --- |
| Stream API output | `dw logs --service api --follow` |
| Read the last 20 database messages | `dw logs --service db --source main --tail 20` |
| Check recent events and operations | `dw events --tail 30` and `dw operation list` |
| Discover built-in and project commands | `dw service list --verbs` |
| Run a parameterized task on the API | `dw task run hello --param name=world --project demo --yes --wait` |
| Run the demo's `mark` task and then restart both backend services | `dw service restart_marked -s @backend --project demo --yes --wait` |

To see the result of `hello`, substitute its operation ID in `dw logs --source op:<ID>`. You should see `hello world`. The demo fixes the target of `hello` to `api`, while `mark` takes the services you select at runtime.

For asynchronous operations, exit code 0 means the manager accepted the request. Use `--wait` when the next command depends on success. If a client times out, check `dw operation get <ID> --wait` before retrying. [Exit codes](docs/USAGE.md#退出码)

<a id="background-services-come-first"></a>

## Connect your own services

**Foreground process.** Save this complete example as `dw.yaml` and validate it with `dw config validate -f dw.yaml`. Replace the command with an application that stays in the foreground. `dw` captures its output and tracks its exit status.

```yaml
schema_version: 2
project_id: heartbeat-demo
services:
  heartbeat:
    mode: foreground
    foreground:
      run:
        command: [/bin/sh, -c, 'while true; do echo heartbeat; sleep 2; done']
        literal_args: [2]
      stop_timeout: 5s
```

Each `command` is an argument array. `literal_args: [2]` passes the third item to the shell without `dw` interpolation. [More YAML examples](docs/USAGE.md#为自己的项目写配置)

**Existing daemon.** Supply `daemon.start`, `daemon.stop` and either a reliable `daemon.pid_file` or a read-only [inspection script](examples/demo/admin/daemon.py). A missing PID file defaults to `unknown`. Set `missing_means_absent: true` only when the file exists for the service's entire lifetime. Existing start and stop scripts can use `response: exit_code`. [Script protocol](docs/SCRIPT-PROTOCOL.md)

<a id="run-on-a-machine-or-in-a-container"></a>

## Run the manager

Choose a persistent, writable directory and initialize it once. An explicit `--root` overrides `DW_ROOT`, which takes precedence over a [deployment-root file](docs/USAGE.md#固定程序使用的部署目录) beside the executable.

```sh
export DW_ROOT="$HOME/.dw"
dw deployment init
```

- **Detached** · `dw start -f dw.yaml` keeps supervising after you close the terminal.
- **Foreground** · `dw run -f dw.yaml` runs under systemd, launchd or a container supervisor.
- **Recovery** · Set retry limits, backoff and hang checks per service. A manual stop persists across manager restarts. During maintenance use `dw recovery pause -s <ID>` and `dw recovery resume -s <ID>`.
- **Configuration** · `dw config reload -f dw.yaml --wait` previews changes and applies them after confirmation, keeping running instances. `dw config apply -f dw.yaml --wait` restarts the manager and interrupts foreground services. [Reload boundaries](docs/USAGE.md#修改并应用配置)
- **Shutdown** · `dw manager shutdown --wait` stops foreground services and leaves daemons running for later adoption. Use `--stop-daemons` to name daemons or `--all-daemons` for all included daemons. An external supervisor or container shutdown may still terminate them.

### Architecture

```mermaid
flowchart LR
  client["dw CLI / TUI"] <-->|Local Unix sockets| manager["dw manager"]
  config["Project YAML"] --> manager
  manager -->|Launch and supervise| fg["Foreground processes"]
  manager <-->|Scripts and identity checks| db["Existing daemons"]
  manager <-->|Read and write| root["Local state and logs"]
```

The manager keeps collecting main-process CPU and memory samples when clients disconnect. Detail shows [ten-minute plots and 24-hour summaries](docs/USAGE.md#主进程资源统计).

**What does supervision cost?** In a [30-second test on macOS arm64](docs/RESOURCE-USAGE.md), the `dw` 1.3.0 manager supervising 20 idle services averaged **0.39% of one CPU core** and **20.35 MiB RSS**. This measurement excludes the TUI. Active logs and health checks can change the cost.

## Upgrading

Check the installed binary with `dw --version` and the source version in [Cargo.toml](Cargo.toml). See the [changelog](CHANGELOG.md) for migration notes.

- **From 1.0.x** — YAML schema 2 and state format 4 are unchanged. Update both manager and client for resource history. The local log clock and wrapping fixes only need a new client.
- **From 0.5 or earlier** — [Replace `argv` with `command`](docs/USAGE.md#从-05-及更早版本升级配置) before upgrading.

## Development and verification

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- --version
```

Tests use real processes, Unix sockets and pseudo-terminals. Run them on a machine or independent container with no other `dw` manager. For the Tencent Linux x86_64 production target (kernel 3.10, glibc 2.17), verify the release binary on a matching VM. [Linux deployment guide](docs/LINUX.md)

[Implementation map](docs/IMPLEMENTATION.md) · [Technical design](docs/TECHNICAL-DESIGN.md) · [Module designs](docs/design/README.md) · [Acceptance checks](docs/PRD-ACCEPTANCE.md)
