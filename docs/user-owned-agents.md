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
    "keywords": ["activity history", "scan focus", "최근 입력"],
    "decisions": [{
      "id": "UX-49",
      "state": "accepted",
      "change": "Show the latest fifteen entries on wide screens.",
      "preserve": ["Keep the saved history and its order."],
      "reason": "Keep recent activity visible while scanning.",
      "reopenWhen": "A smaller screen cannot show the scan input.",
      "source": {
        "path": "docs/activity.md",
        "commit": "0123456789abcdef0123456789abcdef01234567",
        "line": 1250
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
project's local Git checkout. Supply aliases in the language people use.
An alias matches only when its complete words occur in the task; a short
standalone uppercase acronym does not select a decision. Hyphenated, underscored or
numbered IDs such as `UX-49` also match as complete identifiers. Mark exploring
options `proposed` and earlier decisions `superseded`. When the owner corrects
a decision, update the current entry and reference and preserve the independent
requirements. The optional source line is an owner-maintained navigation hint,
not a verified excerpt or a second approval.

To connect an accepted decision to a regression, put a relative Markdown test
link in the ordinary prose on its cited line. Put the bracketed label directly
before the parenthesized destination with no intervening space or line break.
Use a bare relative path and optionally a single `#L` line number. The example
shows the two parts separately.

```markdown
[Reject a repeated prompt]
(../tests/flow.py#L42)
```

Links in HTML comments or top-level backtick and tilde fences are ignored.
The Lead and Worker receive a `regressionChecks` reference when their
observe scope permits the test and the cited note and test blobs still match
the local committed HEAD, regardless of uncommitted working-tree content. The
reference names the test's proven revision. Exitbind can identify a large test
this way using metadata alone. Changed or unavailable in-scope evidence is
marked as incomplete, and only current references are included. These links
share the bounded budget with the general test search. The delivery preserves
decision text ahead of optional linked checks when space is limited.

Commit references identify exact regular repository files, including documents
too large to load as a whole. Decision sources show a path-proven revision
of the same blob rather than exposing an unrelated nominal commit. A shallow
or otherwise unprovable local history leaves revision clues unavailable;
Exitbind does not fetch missing ancestry. The view drops out-of-scope entries, reports
unusable in-scope sources, and finds shared paths from metadata before reading
a bounded set of changed hunks. A `partial` result means some changes could
not be inspected within limits; check the scoped comparison and focused tests
at the listed revisions. Comparisons omit nominal endpoints that are not
established by an allowed changed path and show permitted path references
when available. A shared path is not necessarily a conflict. A test path is
a candidate, not a command or a passed result; it names a revision of that
permitted path, not an unrelated private HEAD. Unauthorized reads,
implicit fetching and automatic merge are not part of this feature.

For a Lead preparing a task, read
`exitbind project context --task "Change activity history" --json`. The same
selector runs on ordinary Lead and worker assignments. The complete current
Work detail shows `recipientContext.productContext` when selected, including
after resume. Current display replaces earlier selected context when the
decision file or a source changes. The view carries advisory project data.
It grants no permission, proves no check result and requires no new Work for
a direct change.
