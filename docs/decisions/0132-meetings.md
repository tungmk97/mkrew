# 0132 - Meetings

- Date: 2026-12-23
- Status: accepted (SPEC §1, §4, §5, §7, §8, §20O)
- Protocol: 68 to 69. Migration: 0026.

## Context

The user is Vietnamese and often meets clients who speak English.
They want to read what the client says in Vietnamese while the client still talks, with headphones on, and to keep the transcript and their own notes.
The computer has no GPU.
ADR 0045 already sends recorded speech to a hosted API, for voice input.

## Options

Where capture and streaming run:

- The daemon.
  A UI crash or restart does not lose the meeting, and the daemon already owns SQLite and the keyring.
- The UI process.
  It could use the voice input code, but closing the app would end the meeting.
- A separate process.
  As robust as the daemon, with one more program to package and update.

Which speech model:

- A hosted real-time model with translation.
- A local model, which is too slow for live translation without a GPU.

## Decision

- The daemon captures the output device in loopback and the microphone with `cpal`, and streams each to Soniox (`stt-rt-v6`) over a WebSocket.
  Soniox sends the transcript and the translation on the same stream.
- Connecting races the provider's addresses (RFC 8305), because on one network its IPv6 addresses drop every packet and only IPv4 answers.
- One meeting is live at a time.
  Meetings, rows, notes and keywords are saved in SQLite, and the key in the OS keyring.
- The key and the text of a meeting never reach a log.
  The WebSocket library logs whole messages at `trace`, so the daemon's log filter keeps it at `info`.
- The provider address can be changed only to `ws://127.0.0.1:<port>`, for tests, so the key cannot go to another host.

## Measured latency

Three runs of 2 minutes, loopback from Bluetooth headphones, two Windows voices (spec section 5).

| | Median | 90% |
|---|---|---|
| English text after the words are spoken | 1.10 s | 1.17 s |
| Vietnamese text after the words are spoken | about 1.55 s | about 2.35 s |

A real Teams or Zoom call, headphones in call mode, real accents and noise were not measured.

## Consequences

- The client's audio goes to Soniox, which states that it stores neither audio nor transcripts.
- A meeting costs about $0.30 per hour for both sources.
- Windows only.
- No audio is kept on disk, so a gap in the transcript cannot be filled later.
