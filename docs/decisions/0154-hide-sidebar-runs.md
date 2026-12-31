# 0154 - The sidebar's Runs rows are hidden for now

- Date: 2027-01-01
- Status: accepted, temporary (SPEC §10; amends ADR 0143 and ADR 0152)
- Protocol: none. Migration: none.

## Context

The user wants the Runs group out of the workspaces in the left sidebar for the time being.

## Decision

- `SHOW_RUNS` in `crates/mkrew-ui/src/shell/sidebar_list.rs` is `false`: no workspace lists its Runs row or run commands.
- The code of the rows stays. Setting the constant to `true` brings them back.
- It is not a setting: the change is temporary.

## Consequences

- Run commands are started, restarted and stopped from the command palette, or from the Run button with `[ui] run_button = true`.
- With the button off (the default), only the `run` tab shows that commands run.
