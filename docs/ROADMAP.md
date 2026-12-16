# Roadmap

Candidate big features for Margin. This is a living wish list, not a promise: nothing here is
scheduled, and the roadmap creates no issues on its own. When the owner picks an entry it becomes
an `epic` issue, which the triager splits into S/M children. Issues are linked by number only
(their state lives in the tracker); everything marked *shipped* is described in the
[README](../README.md).

## Already shipped (not roadmap)

Checked against the README on `main`; don't re-propose these:

- Encrypted headings (`:crypt:`, `Space n q`) - epic #1084 is still open but its children are done.
- Scripting and bundled packages (init scripts, "Bundled packages" setting).
- Publishing and export: `Space n E` publishes `:publish:` notes; HTML/MD/PDF exports.
- Calendar read integration: `activity_calendar` (.ics/https) feeds the day plan, Month calendar and meeting notes; `calendar_file` writes an .ics of tasks.
- Local AI chat, semantic index (Ollama or built-in embedder), `~` search by meaning, related notes.
- MCP server (`margin --mcp`) with read tools, prompts and opt-in write tools.
- ActivityWatch suggestions, Margin's own activity files, learned activity rules, mic/camera-in-use signal.
- Looks and layouts (`retro`, `emacs`, `compact`, `rail`) and user look files.

## Now: finish what is open

| Candidate | Open issue | What is still missing |
|---|---|---|
| MCP: every feature, not just notes | #928 | Reads and note/task writes exist; the owner's ask is "every feature" (time clock control, settings, journal, reviews) plus diagrams in notes. Audit which features have no tool. |
| Activity detection | #125 | Most items are built (suggestions, rules, editor watchers, own watcher, mic/camera). Remaining: threshold tuning on real data and the bundled-model decision recorded in the issue. Likely closeable after an audit. |
| AI chat and embeddings | #304, #470 | Chat and the semantic index ship. Audit what the issues still ask for (e.g. better ranking, chat actions that edit) and close or split. |

## Next: described but not designed

| Candidate | Open issue | Pitch |
|---|---|---|
| New UI/UX | #251 | No description yet. Looks and layouts exist, so the open question is what is still wrong: navigation, density, onboarding, mobile-sized windows. Needs the owner to say. |
| Themes | #1307 | No description yet. Light/dark, `look` and look files exist; missing is probably a theme gallery or import/export of themes. Needs the owner to say. |
| Better testing and bug reporting | #252 | In-app "report a bug" with logs attached (no notes content), and broader e2e coverage. Medium risk: privacy of attached data. |

## Later: proposed (no issue yet)

| Candidate | Size | Pitch and risk |
|---|---|---|
| Mobile / quick capture | L | Capture a task or journal line from a phone into the synced notes folder (a tiny app, share-sheet or email-in). Fits the file-first model: it only has to append to an inbox org file. Risk: a second platform to build and sign. |
| Multi-device sync beyond file sync | L | Today Margin relies on Emacs, git or a sync tool and merges non-overlapping edits. A built-in sync (or a git-backed one-click setup) would remove the setup step. Risk: user-file conflicts; needs migration and backup rules. |
| Collaboration | L | Shared notes or a shared task list with teammates. Org files are single-user by design, so this is the largest departure. Risk: identity, merge semantics, privacy. |
| Calendar write-back / two-way sync | M | Reading calendars is done; creating or moving events from scheduled tasks (CalDAV) is not. Risk: duplicate or clobbered events; start one-way. |

## How to use this file

Name an entry in an issue comment (or label an existing issue `epic`) to promote it. Remove an entry
when it ships and move it to the list above only if it is worth remembering as done.
