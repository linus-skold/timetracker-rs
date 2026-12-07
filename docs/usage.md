# Usage

## Commands

### `tt start <description> [-p <project>] [-s <time>]`

Start tracking a new task. Only one task can be active at a time.  
Tags can be embedded inline using `#tag` syntax.

- `-p` / `--project` — project this entry belongs to *(optional)*
- `-s` / `--start` — back-date the start to a time of day today *(optional)*
- `--data` — a JSON object of custom data *(optional; see [Custom data](#custom-data))*

The start time is a clock time written the way you say it — `9.30`, `9:30`,
`0930` or a bare `9` — always on today's date. A time still to come today is a
usage error: the flag back-dates a task that was already underway, it does not
schedule one.

```sh
tt start Working on login page
tt start Fixing auth bug #backend #bugfix
tt start -p timetracker -s 9.30 Reviewing the release notes
tt start Reviewing the PR --data '{"pr": 42}'
```

---

### `tt stop`

Stop the currently active task and record its duration.

```sh
tt stop
```

---

### `tt log -d <description> -t <duration> [--tags <tags>]`

Log a completed task with an explicit duration. Useful for recording work after the fact.

- `-d` / `--description` — description of the task
- `-t` / `--time` — duration (see [Duration Format](#duration-format))
- `--tags` — comma-separated list of tags *(optional)*
- `--data` — a JSON object of custom data *(optional; see [Custom data](#custom-data))*

Tags can also be embedded inline in the description using `#tag` syntax. Both styles can be combined.

```sh
tt log -d "Code review" -t 45m
tt log -d "Deploy to staging" -t 1h30m --tags devops,deployment
tt log -d "Fix #frontend bug" -t 2h --tags bugfix
```

---

### `tt today`

Show all entries logged today as a table, with a total. Columns: ID (the entry uuid),
Title, Start–End (HH:MM–HH:MM, or HH:MM– active while it runs) and Duration.

```sh
tt today
```

---

### `tt show <ref>`

Print one entry as JSON, in the shape `tt edit` accepts. `<ref>` is the numeric id or
the uuid (any case). An unknown ref is an error.

```sh
tt show 12
tt show 3f2b8c1e-5d4a-4e0b-9c7a-1a2b3c4d5e6f
```

---

### `tt edit [<ref>] --json '<json>'`

Change some fields of one entry. Only the keys you give change. Editable keys:
`description`, `project` (`null` clears), `tags`, `start_time`, `end_time`
(`null` makes it active), `idle`, `data` (an object, or `null` to clear).

Name the entry with `<ref>`, or with an `id` or `uuid` key in the JSON. `id` and
`uuid` only select; they never change. A selector that points at a different entry,
an unknown key, an `end_time` before `start_time` or a second active entry is an
error, and nothing is written. When a patch changes `start_time`, `end_time` or `idle`, each `idle` interval must end after it starts and lie inside the entry. `id` may be a number or a numeric string, and `uuid` a uuid string. On success it prints the updated entry as `tt show` does.

```sh
tt edit 12 --json '{"description": "Review PR", "project": null}'
tt edit --json '{"id": 12, "end_time": null}'
```

---

### `tt export [--output <path>]`

Write all entries as JSON to move them to another machine. By default the JSON goes
to stdout, and nothing else goes there. With `--output` the JSON goes to the file.
Use `--output` as the main form. In Windows PowerShell 5.1, `>` writes UTF-16, and
`tt import` rejects that file. `tt export` refuses an `--output` path that is the live
`data.json`.

The file is an object with the keys `format` (`tt-export`), `version`, `exported_at`,
`schema_version` and `entries`. Each entry has the same shape as in `data.json`.
Only entries are exported. Agent marks, dismissed spans and the config stay local.

```sh
tt export --output entries.json
tt export > entries.json   # not in Windows PowerShell 5.1
```

---

### `tt import <path> [--replace]`

Read a file from `tt export`. Use `-` as `<path>` to read stdin.

By default `tt import` merges the file by `uuid`. It adds each entry that the local
store does not have. It skips each entry whose `uuid` is already here, and it does not
change that local entry. Each added entry gets a new local `id`. You can run the same
import again: the second run adds 0 entries. The command prints the number of entries
added and skipped.

With `--replace`, the file replaces all local entries. Before it does this, `tt import`
copies `data.json` to `data.json.bak-<timestamp>` in the same directory and prints the
path of the copy.

The command checks the whole file before it changes the store. It rejects a file with
a wrong `format`, an unknown or newer `version`, a newer `schema_version`, an entry
without a `uuid`, or a `uuid` that occurs twice. It also rejects an import that would
leave two running entries. In that case, stop the local entry and import again. If the
command fails, it does not change `data.json`. With `--replace`, a backup file can stay
after a failure. `tt import` reads UTF-8 and ignores a leading BOM. It rejects UTF-16.

```sh
tt import entries.json
tt import --replace entries.json
ssh other-machine tt export | tt import -
```

---

### `tt report [--week|--all|--since <date>] [--until <date>] [--project <name>] [--json]`

Roll up logged time by project and item, with a per-phase breakdown.

- `--week` — this week, from Monday
- `--all` — every entry, unbounded
- `--since <YYYY-MM-DD>` — from that date onwards
- `--until <YYYY-MM-DD>` — up to and including that date; narrows one of the three
  scopes above and is a usage error without one
- `--project <name>` — only entries whose project is `<name>`
- `--json` — machine-readable output

With no scope it reports today. Project totals come from each entry's **project
field** (`--project` on `tt start` / `tt log`), never from its tags.

A trailing `*` marks an item with a running entry. When spans overlap, the report
says so: `tt log` back-dates from now, so entries logged in a batch claim
overlapping slots — the totals stay right, the timeline does not.

```sh
tt report
tt report --week
tt report --since 2026-08-01 --until 2026-08-05
tt report --project timetracker-rs --json
```

---

### `tt list [-n <limit>]`

Show the most recent entries across all days (defaults to the last 20).

```sh
tt list
tt list -n 50
```

---

### `tt status`

Show the currently active task, when it started, and how long it has been running.

```sh
tt status
```

---

### `tt active`

Prints `true` if a task is currently being tracked, `false` otherwise. Useful for scripts and prompt integrations.

```sh
tt active
```

---

### `tt tui`

Open the interactive terminal UI for browsing and managing your entries.
A bare `tt`, with no subcommand, also opens the TUI.

```sh
tt tui
tt
```

**Views.** The number keys pick the period the screen reports on, shortest
first: `1` day, `2` week, `3` month, `4` year, `5` all entries. `h` and `l`
step one period back or forward. The Entries box title names the view,
the period and the sort order, and the first line in the box shows the five
views with the current one marked.

**Heatmaps.** `M` flips the open view between its entry list and a heatmap of
the same period. Each heatmap is a grid with two axes. A cell becomes darker
as more of its own span holds time. The year view opens as a heatmap; the
other views open as lists. `m` shows or hides the per-project heat strips in
the Summary box, which start hidden. The app keeps both choices for the next
run.

**Heatmap axes.** The day view puts the time of day across and one project on
each row. The week view puts the weekdays across and the blocks of the day
down, midnight at the top. The month view puts the days of the month across
and the same blocks down. The year view puts one week in each column and one
weekday on each row. The all view stacks one year band on another, the newest
year at the top. In the day view and the all view, `j` and `k` scroll the
project rows or the year bands that do not fit.

**Columns.** `c` opens the column picker. `j`/`k` move the highlighted row,
`1`-`9` gives it a number, and `0`, space or Backspace clears it. A lower
number sits further left; a column with no number stays hidden. `Enter`
applies the order and writes it to `[layout].columns`; `Esc` cancels and
changes nothing.

---

### `tt update [--check] [-y|--yes]`

Check GitHub for a newer release and, unless `--check` is passed, download
and install it in place.

```sh
tt update           # install the latest release, with a confirmation prompt
tt update --check   # only report whether a newer version exists
tt update -y        # skip the confirmation prompt
```

`tt` also checks for a newer release on startup, at most once a day, with a
short network timeout so a slow or offline connection never makes a command
feel slow. When one is found, the CLI prints a one-line note to stderr and
the TUI shows it in the status bar.

Turn the automatic check off with `auto_check_updates = false` under
`[general]` in the config file (see [Configuration](#configuration)), or by
setting `TT_SKIP_UPDATE_CHECK=1`. It's also skipped automatically whenever a
`CI` environment variable is set.

If you installed the Flatpak build, update with `flatpak update` instead —
`tt update` won't try to replace a binary it can't write to.

### `tt skill install [--agent <name>]... [--all] [--dir <path>] [--no-hooks]`

Install the `tt-time-logging` agent skill, and Claude Code's hooks for it.

```sh
tt skill install                       # every agent found on this machine
tt skill install --agent copilot       # a named agent, repeatable
tt skill install --all                 # every agent it knows
tt skill install --no-hooks            # the skill only
tt skill install --dir <skills dir>    # a directory, for an agent it doesn't know
```

Known agents are `claude`, `codex`, `copilot` and `gemini`. An agent counts as
installed when its own directory (`~/.claude`, `~/.codex`, `~/.copilot`,
`~/.gemini`) exists. Codex, Copilot and Gemini all read `~/.agents/skills`, so
they share one copy. With no agent on the machine, the install falls back to
Claude Code's directory.

The skill files are built into the binary, so this needs no network and no
`npx`. Run it again to update: it overwrites the files it owns, so upgrade
`tt` first. `TT_SKILL_DIR` pins the install to one directory, as `--dir` does.

The hooks half needs Node.js on your `PATH`, and is skipped when there is no
`~/.claude`. See [the readme](../readme.md#the-agent-skill) for what each hook
does, and for how to remove them.

### `tt skill targets`

List the agents `tt skill install` knows, the directory each is served from,
and which of them are on this machine.

```
AGENT     NAME            SKILLS DIRECTORY      STATUS
claude    Claude Code     ~/.claude/skills      installed
codex     Codex CLI       ~/.agents/skills      not found
copilot   GitHub Copilot  ~/.agents/skills      not found
gemini    Gemini CLI      ~/.agents/skills      installed
```

### `tt skill show` / `tt --skill`

Print the `SKILL.md` file that is built into the binary to stdout. The output
has no banner and no update notice, so you can redirect it to a file.

```
tt --skill > SKILL.md                      # bash, zsh, fish
tt --skill | save path/to/SKILL.md         # Nushell
```

### `tt mcp`

Serve the agent time-logging tools to an MCP client over stdio, so an agent logs
time through typed tools and not shell commands. The tools are `agent_begin`,
`agent_touch`, `agent_end`, `agent_cancel`, `agent_resolve`, `agent_dismiss` and
`open_marks`. Each one does what the `tt agent` command of the same name does.
`open_marks` returns the data of `tt agent list` as JSON.

```sh
claude mcp add --scope user tt -- tt mcp
```

`phase` is one of `plan`, `impl`, `qa`, `review`, `docs`, `spike`, `explore` or
`ops`. `issue` is a number or `"-"`. `project` is required on every tool that takes
one, and the server does not guess it. Name it as the skill's Naming rule says:
`$TT_PROJECT` if not empty; else the main repo's directory name, which is right in a
worktree; else the top-level directory name; else the current directory name. The
activity hook uses the same rule. `open_marks` with no project lists the marks of
every project, as `tt agent list` does.

A close that the CLI refuses with exit 65 comes back as a tool error with
`refused: "gap"`, the gap, both totals and `options`. Call `agent_end` again with
one of the `options` (`full` or `trim`), or with `minutes`. `trim` is not always
offered: it can leave no time inside the mark to log. If the entry
is logged but its mark cannot be cleared, the result is a success with
`mark_cleared: false` and a `next` field. Do not retry the close; call `agent_cancel`.

stdout carries protocol frames only. The server prints no update notice, and its
diagnostics go to stderr. It reads the same stores, config and environment
variables as the CLI.

### `tt completions [shell]`

Print the shell completion hook for `bash`, `zsh`, `fish`, `powershell`,
`elvish` or `nu`. With no argument the shell is detected from `$SHELL`; pass one to
override. The installers print this suggestion for your shell after
installing. Evaluate it at shell startup:

```sh
eval "$(tt completions zsh)"      # ~/.zshrc
eval "$(tt completions bash)"     # ~/.bashrc
tt completions fish | source      # ~/.config/fish/config.fish
```

Completion then covers subcommands and flags, and completes live values from
your own store: `--project`, and the project, issue and phase positionals of
`tt agent`. Issues are scoped to the project already typed on the line.

Evaluate the hook at startup rather than saving its output: it embeds the
absolute path of the `tt` binary that produced it, so a saved copy breaks the
moment the binary moves or is upgraded in place.

Nushell is the exception: it has no `eval`, so save the script once into the
autoload directory. It calls `tt` by PATH name, so the saved copy stays valid
across upgrades. Requires nushell 0.108 or newer (the `@complete` attribute).

```nu
mkdir $nu.user-autoload-dirs.0
tt completions nu | save -f ($nu.user-autoload-dirs.0 | path join tt-completer.nu)
```

The hook is verified to load and register in bash 3.2 and zsh 5.9, and in
nushell 0.115.1 (the `@complete` wrapper form, which passes `tt tui` and
`tt report` through unchanged). For fish, powershell and elvish only the generator's output is checked: no shell has
parsed those scripts here, so treat them as untested.

---

## Duration Format

Durations are used with `tt log -t`. Supported formats:

| Input   | Meaning         |
|---------|-----------------|
| `2h`    | 2 hours         |
| `45m`   | 45 minutes      |
| `1h30m` | 1 hour 30 min   |
| `1h 30m`| 1 hour 30 min   |
| `90`    | 90 minutes      |

`h`/`m` may be upper or lower case. Anything outside these forms — `hello`,
`1x30`, `-45m`, `1h30` — is a usage error, not a zero-length or partially
honoured entry.

---

## Tags

Tags can be added to any entry in two ways:

1. **Inline** in the description using `#` prefix: `tt start Working on #frontend`
2. **Explicit flag** with `tt log --tags tagA,tagB,tagC`

Both methods can be combined and duplicates are automatically removed.

---

## Custom data

Any entry can carry a JSON object of its own, for information tags and a
description have nowhere to put — a PR number, a build id, whatever the caller
wants to read back later.

```sh
tt log -d "Code review" -t 45m --data '{"pr": 42, "repo": "timetracker-rs"}'
tt agent end tt 69 impl "json data field" --data '{"pr": 74}'
```

The value must be a **JSON object**. Invalid JSON, or valid JSON that is not an
object (a bare number, a string, an array), is a usage error — the entry is
never recorded with the field silently dropped.

`--data` is accepted by `tt start`, `tt log`, `tt agent item` and `tt agent
end`. In the TUI, the entry form's **Data** field edits the same value as one
line of compact JSON, and refuses to save what it cannot parse; the entry detail
popover (`Enter`) lists it as key/value rows under a **Data** header, with
nested keys flattened to `review.by` and array elements to `files[0]`.

Trimming an entry copies its data onto every piece.

### Well-known keys

Unknown keys are always kept, whoever wrote them, so a tool that wants fields of
its own takes its own top-level namespace rather than adding to another's.

`task` names the unit of work inside the issue that the tags cannot carry, and
`agent` is the namespace for agent work:

| Key | Written by | Value |
|---|---|---|
| `task` | the caller, via `--data` | a free string naming the unit of work inside the issue, e.g. `"#175"`; optional |
| `agent.label` | `tt` | the `--agent <label>` the close was made under |
| `agent.session` | `tt` | the activity session the work belongs to, written by `tt agent resolve` and by `tt agent end --session <id>`; the audit reads it as covering that session's rows and no other |
| `agent.model` | the caller, via `--data` | the model that did the work, e.g. `opus` |
| `agent.effort` | the caller, via `--data` | the reasoning effort it ran at, e.g. `high` |
| `agent.tokens.input` | the caller, via `--data` | input tokens, a number |
| `agent.tokens.output` | the caller, via `--data` | output tokens, a number |

```sh
tt agent end tt 163 review "read the diff" --agent code \
  --data '{"task": "#175", "agent": {"model": "opus", "effort": "high", "tokens": {"input": 1200, "output": 300}}}'
```

`tt agent end --agent <label>` merges `agent.label` into whatever `--data`
passed, and `--session <id>` merges `agent.session` the same way. A key the
caller wrote itself wins, and an `agent` key that is not an object is a usage
error.

---

## Data storage

Entries are stored as JSON in your OS's standard data directory (via the `directories` crate), e.g. `~/.local/share/tt/data.json` on Linux or `%APPDATA%\tt\data\data.json` on Windows.

## Configuration

Theme colors, icons, duration-color thresholds, and the default `tt list` limit can be overridden with a TOML config file at:

- Linux/macOS: `~/.config/timetracker-rs/config.toml`
- Windows: `%APPDATA%\timetracker-rs\config.toml`

All fields are optional; anything left unset falls back to the built-in default.

```toml
# Optionally pull in settings from another file first; this file's own
# values (below) then override anything the included file sets.
include = "~/dotfiles/timetracker-theme.toml"

[theme]
accent = "#8ab4f8"
active = "#81c78a"
inactive = "#909090"
header_bg = "#303030"
selected_bg = "#424242"
highlight = "#ffd54f"
duration_high = "#ef9a9a"
duration_med = "#ffe082"
duration_low = "#a5d6a7"
error = "#ef5350"
border = "#585858"
title = "#bababa"
group_header_bg = "#302838"
member_bg = "#201c2c"
day_header_bg = "#263044"
overlay_bg = "#1c1c1c"
heatmap_empty = "#2d2d2d"
heatmap_level1 = "#9be9a8"
heatmap_level2 = "#40c463"
heatmap_level3 = "#30a14e"
heatmap_level4 = "#216e39"

[icons]
active = "▶️"
stopped = "⏹️"
logged = "📝"
warning = "⚠️"
calendar = "📅"
list = "📋"
agent = "🤖"

[duration]
entry_high_hours = 4   # single-entry duration coloring
entry_med_hours = 2
day_high_hours = 8     # daily-total duration coloring (week view)
day_med_hours = 4

[list]
default_limit = 20     # default for `tt list` when -n isn't passed

[agent]
max_gap_minutes = 45        # silence between the model's own heartbeats that
                            # `tt agent end` refuses on, and how long past its last
                            # beat a mark keeps vouching
max_unvouched_minutes = 120 # how long a phase the model never touched may run in
                            # total, and how long a never-beaten mark keeps vouching
round_minutes = 0           # 0 logs the actual minutes; N rounds `tt agent end` and
                            # `tt agent item` up to the next N minutes, never below N.
                            # `tt agent audit --auto-log` never rounds.

[layout]
show_projects = true   # whether the Projects, Agent, and Tags panels start open,
show_agents = false    # and whether the Summary starts with its project
show_summary = false   # breakdown open above its total row. Pressing their toggle
show_tags = true       # keys (P/A/S/T) writes this section back.
summary_split = false           # whether the Summary starts split into human and
                                # agent columns (v). Off by default.
summary_follows_filters = false # whether the Summary starts folding the filtered
                                # entries instead of the whole scope (f). Off
                                # by default.
columns = ["date", "start", "end", "description", "tags", "duration"]
                            # the Entries table's columns, in render order. An
                            # omitted name hides that column. Vocabulary: date,
                            # start, end, description, project, tags, duration.
                            # The status icon always draws last and is not a name
                            # here. Absent or empty falls back to the order shown.
                            # The `c` column picker writes this key.

[general]
onboarding = true          # shown until answered; the app then sets this to false
auto_check_updates = true  # startup check for a newer release; see `tt update`
```

`[layout]` and `[general].onboarding` are written automatically the first time
the TUI runs and its onboarding popup is answered (`s` to move on, `Esc` to
skip); `[layout]` is rewritten on every later `P`/`A`/`S`/`T`/`v`/`f` toggle, and
on `Enter` in the `c` column picker, too, which leaves `onboarding` alone.
Neither needs to be hand-edited, though both can be.
Onboarding's second screen offers to run
[`tt skill install`](#tt-skill-install---agent-name---all---dir-path---no-hooks), which installs
the `AGENTS.md` time-logging contract as a skill for your coding agent.

The popup shows once, then the app sets `onboarding = false` so it stays
quiet. Set it back to `true` (or delete the key) to see it again.

`TT_MAX_GAP_MINUTES` and `TT_MAX_UNVOUCHED_MINUTES` override the two `[agent]`
settings for a single invocation.

`TT_DATA_DIR` overrides the directory holding `data.json` and `data.lock`, and
`TT_CONFIG_FILE` overrides the config file path itself. An empty value for either
counts as unset, leaving the defaults above in force.
