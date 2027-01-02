# NCLR voicechat custom PCM input (v1)

This optional host extension lets the existing `voicechat` guest provide
user-selected audio (for example an accessibility audio clip or a local audio
file). It replaces the live microphone source; it does not transmit a second
stream or expose the microphone, voice keys, raw packets, or server addresses.
No new Simple Voice Chat server plugin or protocol is required.

## Wire contract

Use the caller-scoped bulk ConfigFiles path `voice_pcm_v1.bin`. It is only
handled as a voice bridge for mod ID `voicechat`; other callers retain ordinary
per-mod storage. All integers below are little-endian. Feature detection: read
must return exactly 11 bytes, beginning with version 1. Empty/not-found or
other versions mean unsupported. iOS is the supported host platform.

Read: `[version=1, state, credits, generation:u64]`. State 0 selects microphone,
1 awaits a native user decision, 2 selects custom input, 3 means declined.
Credits are the number of frames presently available in the bounded queue.

Write:

- `[1, 1]`: request custom input on an authenticated voice session in ordinary
  push-to-talk mode, while the game is not holding uplink. The native iOS alert
  explicitly asks the user to permit sending mod-supplied audio.
- `[1, 2]`: immediately deselect the source and discard any queued samples;
  normal push-to-talk behavior resumes.
- `[1, 3, generation:u64, PCM...]`: enqueue one to six complete frames. Each
  frame is 960 signed 16-bit mono samples at 48 kHz (20 ms, 1920 bytes).
  The guest must check current generation and credits before writing.
  An invalid batch, wrong generation, unapproved source or insufficient space
  is ignored as a whole; ConfigFiles does not report an accepted frame count.

The guest owns file selection/decoding, resampling, playback controls and pacing.
Do not enqueue an entire file. Submit batches at game-tick cadence according
to credits; the host drains one frame every 20 ms. Silence/underrun sends an
end-of-speech packet, never falls back to microphone. Queued frames expire after
160 ms. Holding uplink clears the queue, suspends transmission and reports zero
credits; no old samples are replayed when the game resumes. Changing voice mode
(including mute), stopping voice, reconnecting/rekeying, leaving the server or
native audio interruption revokes the selection. A late native confirmation
from a previous selection cannot authorize a new one.

Custom audio uses the existing authenticated Opus microphone uplink, with
normal (non-whisper) routing. The server still enforces talking permissions,
groups, voice distance and recipient mute settings. To broadcast nearby rather
than to a group, leave any voice group first. This interface cannot extend the
server's configured voice distance. No audio files are bundled. Users should
only transmit audio they have permission to share.

## Verification

- `cd port/nclr-voice && cargo test --lib -- --test-threads=1`
- The queue test validates consent, generations, bounds, malformed frames,
  denial and expiry; the UDP fixture verifies an authorized frame is encoded
  and sent through the existing microphone packet path, then ends on underrun.
- `scripts/check-voice-contract.py` checks that the original ConfigFiles
  implementation remains unchanged apart from the narrowly scoped adapters.
- On a real iOS device, verify consent, cancel, mute, pause, disconnect and
  server range with two clients. The Linux unit/loopback tests do not establish
  iOS build success or real-server interoperability.

Existing guests keep the unchanged `voice_v1.bin`, `voice_options.bin` and
`voice_groups_v1.bin` formats. This change only supplies the optional host
interface; the music/file-picker UI belongs in a separate guest change.
