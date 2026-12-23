# Skills for your agent

Agents don't know Flowt, because it is younger than they are. A skill teaches them.

## With one command

```sh
flowt skills
```

This puts two skills where agents look for them, for all your projects:

| Folder | For |
|---|---|
| `~/.claude/skills` | Claude Code |
| `~/.agents/skills` | Codex, Cursor, OpenCode and others |

`flowt skills .` does it for the project you are in alone. They come from the Flowt that
you installed, so they always fit it. Run the command again after an update.

The command is in Flowt 0.1.1 and newer, and `flowt --version` says which one you have.
With 0.1.0, use one of the [other ways](#other-ways).

Then start a new session and ask for something:

> Write a program in Flowt that reads my expenses from a file and shows what I spend per
> month.

## The two skills

- **flowt** is for writing. It has the [whole language on two pages](/agents/guide), how to
  check a program, and how to write it so that a person can follow it.
- **flowt-explain** is for you. Your agent goes through a program with you in plain words,
  and turns what you say into a change.

## Other ways

In Claude Code, as a plugin:

```text
/plugin install flowt --marketplace ahutlet/flowt
```

With the `skills` tool, for many agents:

```sh
npx skills add ahutlet/flowt
```

For any other agent, give it this address:

```text
https://ahutlet.github.io/flowt/agents/guide
```
