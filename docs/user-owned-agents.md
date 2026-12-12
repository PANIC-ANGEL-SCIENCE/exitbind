# Your own project agents

Use an approved project-local `your.soulmate/` directory as the source of your
profiles and reusable skills or lenses. This is an opt-in convention using
existing configuration, not a new runtime or a migration of existing agents.

```text
YOUR-PROJECT/
├── exitbind.json
├── your.soulmate/
│   ├── agents/my-agent/profile.md
│   └── lenses/availability.md
├── exitbind/agents/          # existing profiles stay here
├── .exitbind/               # private records stay here
├── .codex/                  # approved host projections stay here
└── .claude/
```

After approving the source and configuration change, ask your lead to point
the chosen agent's existing `profile` field at
`your.soulmate/agents/my-agent/profile.md`. Keep its role, workflow mapping,
boundaries and native name explicit. A display name changes no authority.
The profile is read directly; there is no second editable canonical copy.
Do this before beginning new Work. Existing Work keeps its frozen configuration
and reader; retain that configuration and use supported supersession if needed.

Profile paths are relative to **ControlRoot**. In ordinary portable setup it
is the project root. With separate source/control roots, this convention belongs
in the approved ControlRoot; a SourceRoot file cannot escape that confinement.
Skill and lens descriptor/content paths are relative to **SourceRoot**. See
[project placement](project-placement.md) before selecting split-root paths.

For an approved lens, put its content under `your.soulmate/lenses/` and use the
existing [capability preview/select path](project-capabilities.md) with that
content path, the current project identity, configured owner, relevant roles,
task terms and expiry. A named native launch receives the selected profile and
relevant approved lens. Inspection is not acknowledgement or observed use.
For a named child of the native session that holds the Work, `work next`
prints `next.prepareChild`, a `work child prepare` route that selects the lens
files under the ControlRoot's `your.soulmate/lenses/` as perspectives; see
[cross-host continuation](cross-host-continuation.md).
An already-running agent receives no invisible refresh. Changed content,
revocation, wrong project or recipient and unsafe paths retain their refusals.

Keep this directory private by default: add `/your.soulmate/` to the project's
ignore rules before writing private material. Exitbind does not automatically
stage or publish it. The owner may separately choose to track reviewable source
files. Preserve existing custom profiles and host files; never overwrite a
collision or use a symlink to bypass root confinement. Moving existing agents
or historical records needs a separate preview and owner decision.

This route uses existing schema fields and approved resource selectors. Older
readers retain their original configuration and may refuse capability fields;
no current selection is silently copied into an older or active Work.

## Product context

A project can select an owner-maintained product decision file through
`project.productContext.sourcePath` in its project configuration. Use a
SourceRoot-relative file inside the Lead and intended workers' observe
boundaries. Give changes to that file to the project owner or another
authorized decision maintainer. Keep the file outside worker write scopes
when workers should receive decisions without editing them.

```json
{
  "version": 1,
  "topics": [{
    "id": "activity-history",
    "keywords": ["activity history", "scan focus"],
    "decisions": [{
      "id": "recent-window",
      "state": "accepted",
      "change": "Show the latest fifteen entries on wide screens.",
      "preserve": ["Keep the saved history and its order."],
      "reason": "Keep recent activity visible while scanning.",
      "reopenWhen": "A smaller screen cannot show the scan input.",
      "source": {
        "path": "docs/activity.md",
        "commit": "0123456789abcdef0123456789abcdef01234567"
      }
    }],
    "companions": [{
      "base": "0123456789abcdef0123456789abcdef01234567",
      "head": "123456789abcdef0123456789abcdef012345678"
    }]
  }]
}
```

Replace the example revisions with full commit IDs already available in the
project's local Git checkout. Each topic matches when its keywords share a
complete term or phrase with the task. Mark exploring options `proposed` and
earlier decisions `superseded`. When the owner corrects a decision, update
the current entry and reference and preserve the independent requirements.
Commit references identify exact regular repository files. The view drops an
out-of-scope entry and reports unusable in-scope sources. It ranks test
candidates and reports scoped paths that overlap among selected comparisons.
Inspect the indicated code and run the focused check before drawing a behavior
conclusion.

For a Lead preparing a task, read
`exitbind project context --task "Change activity history" --json`. The same
selector runs on ordinary Lead and worker assignments. The complete current
Work detail shows `recipientContext.productContext` when selected, including
after resume. Current display replaces earlier selected context when the
decision file or a source changes. The view carries advisory project data.
It grants no permission, proves no check result and requires no new Work for
a direct change.
