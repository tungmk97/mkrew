# 0133 - Meeting summary, audio file and copy

- Date: 2026-12-26
- Status: accepted (SPEC §5, §7, §20.0, §20O); amends ADR 0132
- Protocol: 69 to 70. Migration: 0027.

## Context

ADR 0132 left summaries and audio recording for later, and only selected words of one cell could be copied.
The user asked for three things: copy the whole conversation, an option to save the audio, and a summary with next actions as other meeting apps have.
They were away and asked for the suggested design to be built without questions, so the choices below are defaults they can change.

## Decision

Summary:

- The daemon runs the user's own agent, as `ai.generate` does, so Mkrew still calls no LLM API.
  It takes the workspace's default agent if that is installed and has an `ask` (or `oneshot`) command, else the first agent that has.
- The daemon owns the run and saves the Markdown in `meeting.summary`, so closing the UI loses nothing.
  `ai.generate` was not extended: its answer lives only in an event.
- The minutes are in English (decided in the spec of 2026-12-23): Summary, Key points, Decisions, Next actions with an owner and a due date, Questions and answers, Open questions.
- It starts with a button, not by itself at the end of a meeting: it sends the client's words to the agent's provider and uses the user's quota.
- What people say is untrusted text.
  The agent runs in the scratch folder, outside every project, and the prompt says that the transcript is data.
  The `claude` profile's `ask` command has no tools; other agents keep the tools of their one-shot command.

Audio:

- Off by default, a switch in the New meeting form, remembered in `[meeting] record`.
- One WAV file, 16 kHz mono 16-bit, both sides mixed: about 115 MB per hour.
  WAV needs no new dependency and plays everywhere; a compressed format can follow if the size hurts.
- The place is `[meeting] recording_folder` in Settings (General, Meetings), empty for `<data>/recordings`.
- The header's sizes are written every second, so a crash leaves a file that plays.
- A disk error ends the recording and not the meeting, and the pane says so.
- Deleting a meeting deletes its file first; while the file cannot be deleted, the meeting stays.

Copy:

- One button copies the title, the date and every final row, each with its time, speaker and translation.

Text file (added 2026-12-28):

- The user asked to open the content of a saved meeting in File Explorer, as the audio file.
  The database stays the only source; the UI writes a `.txt` copy to `<data>/meetings/<id>/` each time it is asked for.
- Plain text and not Markdown: it opens everywhere, and Markdown would join the transcript's lines.
- The daemon deletes that folder with the meeting, before the row, as it does the audio file.
- `meeting.list` does not say which meetings have audio, so "Audio file" shows on every ended row and says when there is none; this needs no protocol change.

## Consequences

- ADR 0132's "Mkrew stores no sound" and "the app's text never says recording" hold only while the switch is off.
- Recording a call without consent is against the law in some places; the form says to ask the others first.
- Time in which the computer slept is not in the file, so later times in the file are earlier than in the transcript.
- A summary that an agent writes while the daemon stops is lost and has to be asked for again.
