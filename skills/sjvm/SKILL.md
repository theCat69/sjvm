---
name: sjvm
description: Install, select, inspect and remove Java JDKs with the sjvm CLI, without interactive prompts. Use when a task needs a specific Java version, when a build fails because of the active JDK, or when asked to install, switch, list or delete JDKs on a machine that has sjvm.
---

# Managing JDKs with sjvm

sjvm keeps JDKs in one or more directories and points a single symlink at the
active one.

## Always use agent mode

Pass `--agent` to every command, or set `SJVM_AGENT=1`. sjvm then never waits for
input: if a decision is needed, it changes nothing, explains the problem on
stderr and exits with status 1. Invalid arguments exit with status 2.

If `--agent` is rejected as an unexpected argument, the installed sjvm predates
agent mode. Tell the user; without it, commands may block on a prompt.

## Commands

| Goal | Command |
|---|---|
| List installed JDKs (`→` marks the active one) | `sjvm --agent list` |
| List major versions available to download | `sjvm --agent versions [--vendor openjdk\|graalvm]` |
| Install a JDK (major versions 8–25) | `sjvm --agent install 21 [--vendor openjdk\|graalvm]` |
| Install from a local `.tar.gz` | `sjvm --agent install 21 --local-archive <path>` |
| Use a JDK for one shell only | `eval "$(sjvm --agent use <name> --local)"` |
| Change the user's active JDK | `sjvm --agent use <name>` |
| Label a JDK with its vendor | `sjvm --agent tag <name> --vendor <vendor>` |
| Delete a JDK | `sjvm --agent delete <name> --yes` |
| Print the config file path | `sjvm --agent config path` |

`<name>` is the JDK's directory name: the last path component shown by `list`,
without the `[custom]` suffix. `use` also accepts part of a name, such as `21`,
but a partial name can match a JDK you did not intend (`8` matches
`jdk-17.0.8`). Prefer the full name.

## Get a specific Java version

1. Run `sjvm --agent list` and look for a suitable JDK.
2. If there is none, run `sjvm --agent install <major>`. It downloads a large
   archive, so allow several minutes. The output ends with the installed path;
   its last component is the name. Installing does not activate the JDK.
3. Activate it with one of the two options below.
4. Check the result with `java -version`.

### For one project or task (preferred)

`--local` prints `export` lines for `JAVA_HOME` and `PATH`, and changes nothing
by itself. Many agent harnesses start a new shell for each command, so load the
variables and run the build in the same command:

```sh
jdk_env="$(sjvm --agent use <name> --local)" && eval "$jdk_env" && java -version && ./mvnw test
```

Assigning first matters: if sjvm fails, the build does not run with the wrong JDK.

`--local` is not supported on Windows. Set `JAVA_HOME` and `PATH` from the path
shown by `list` instead.

### For the user's whole account

`sjvm --agent use <name>` repoints the shared symlink. This affects every shell
and program that uses it, so do it only when the user wants their default Java
changed. If `java -version` still shows another version afterwards, the symlink's
`bin` directory is not first on `PATH`, or `JAVA_HOME` points elsewhere.

## Safety

- **Delete** only when the user asked to remove that JDK. `--yes` is the
  confirmation: do not add it just because sjvm refused without it. Deletion is
  permanent. Run `list` first; if the JDK is active, tell the user.
- **`install --force`** deletes and replaces an existing installation. Use it only
  to repair or replace that JDK.
- **`setup`** is for the first run. It repoints the active JDK to the first one
  found, so do not use it as a harmless refresh.
- **`ui`** is interactive and is refused in agent mode.

## When a command fails

| Message | What to do |
|---|---|
| `Multiple JDKs match` | Re-run with a full directory name from the list, or add `--vendor` |
| `JDK version '…' not found` | Check `list`, then install it |
| `Refusing to delete … without confirmation` | Add `--yes` only if the user asked for the deletion |
| `JDK is already installed` | Use the existing JDK |
| Permission denied | The JDK directory is not writable. Report it; do not retry with `sudo` |
| `outside configured jdks_dirs` | Check `jdks_dirs` in the file printed by `config path` |

If a JDK that exists on disk is missing from `list`, first check `jdks_dirs` in
the config file. `list` reads a cache that `install`, `delete` and `setup` refresh,
so a JDK added by hand can be missing until then. Ask the user before running
`setup`, and restore the previously active JDK with `use` afterwards.
