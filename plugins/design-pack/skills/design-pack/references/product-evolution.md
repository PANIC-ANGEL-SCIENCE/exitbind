# Evolve a product people already use

Use when the product has a recognizable working flow and the request is to improve, mature, consolidate or redesign it. A bounded copy or spacing fix can use the short refinement path in [Lifecycle](lifecycle.md). A task to change a known area is not permission to reset the product, conduct a broad redesign, launch telemetry, or ship.

## 1. See the current product before arguing with it

Start with the current build or editable artifact, not an earlier mockup or a component in isolation. Record its version, target users, representative tasks and variants, and what you actually opened or ran. Use an approved representative input. Contrast how people actually use it with what the interface appears to imply. Inspect adjacent surfaces only when they share the same task, state, or component. If runtime or a role is inaccessible, name that limit; screenshots, source and workflow descriptions are useful but different evidence.

For one representative flow, name what must improve and what must survive: learned gestures, recognizable identity, selection, data and progress, permissions, escape/undo and other working paths as relevant. Separate **observed**, **reported**, and **hypothesized** friction. Popularity can reflect the audience an old product serves, not every audience it should serve.

## 2. Turn the complaint into a testable change

Translate feedback into a user goal, an observable signal, and a check that would change the decision. Example: after reopening a partially completed inventory count, a worker should recognize the existing state and resume from the right place. Compare successful resume and mistaken restarts under the same scenario. Protect completed records from edits and keep scan capture functioning. Prefer a short timed task or paired observation over a new dashboard; use existing authorized metrics if useful. Report unavailable or weak evidence rather than inventing an effect size.

Prioritize by task impact, recurrence, certainty and reversibility, not defect count. Choose the smallest coherent scope: **local repair**, **shared-pattern change**, or **workflow redesign**. A repeated symptom warrants tracing its owner and comparing siblings before changing every instance. If fixing it needs a different task meaning, permission boundary, destructive migration or public rollout, make that decision explicit with the owner. If a measured complaint is actually aesthetic, name the flaw in hierarchy, optical balance, image behavior or craft and compare it at use size; do not disguise it as a usability metric.

## 3. Make a comparison that can overturn the idea

A clear repair needs the current state and one targeted revision, not three invented alternatives. When the cause or direction is uncertain, compare the existing product, a small correction and a broader change only if each tests a distinct explanation. Use equivalent content, tasks, viewport, theme and starting state before judging; keep the strongest relevant results, not every sketch. Prefer a small working slice through the real entry point when behavior matters. Use the [screen route](screen-production.md) for visual construction and [validation](validation.md) for evidence.

## 4. Coordinate by decisions and evidence, not job titles

One maker can run the whole small change. For material work, the lead owns the improvement question, preserved behavior and final integration. Delegate only independent questions such as current-flow reproduction and comparable artifact research; use disjoint ownership for simultaneous edits, or serialize changes to shared UI. Downstream work waits for the decisions it depends on. Reuse native host assignments, permissions and [Exitbind](exitbind.md) records; no parallel approval system is needed.

Use a short handoff: **question, baseline and permitted sources, preservation rules, artifact ownership, expected return, current next action**. Keep one versioned decision record, not a shared scratchpad as source of truth. A reviewer should get the current result and the baseline plus the task and evidence boundaries, not just the maker's rationale. Ask separately (1) did the promised task improve without breaking its safeguards; (2) does the result meet the intended craft and system standard? Same-pass self-review is useful but not independent. Reopen the affected finding after a change; if a second pass produces no new evidence, stop recycling fixes and revise the hypothesis or report the gap.

When a repeated complaint concerns icon or control alignment, take the [alignment pass](interface-craft.md#alignment-pass) through the shared component and its current siblings. Treat earlier screenshots and corrections as hypotheses for the current build; inspect untouched cases too. A local correction should have a regression at the layer that caused it, not become a new global visual rule.

## 5. Verify the combined slice and hand it off

Use the same representative inputs before and after. Include a case that visibly fails before the change, where available, and a preservation check that would fail if a working behavior regressed. Select relevant adjacent variants: e.g., narrow layout, longer translation, keyboard, which role can act, error/recovery or existing saved data. Confirm tests would detect the changed behavior, not merely pass on the new version. Compare actual artifacts and recorded outcomes, not only screenshots or CI. Mark visual quality, observed behavior and unverified live conditions separately. Version rollout, monitoring and rollback only within approved scope. Report the chosen change, what stayed intact, what was checked, what is unknown, and which decision or evidence is next.

The optional [improvement note](../templates/product-improvement.md) is a private worksheet, not a gate. A local repair can fit in a few lines.
