# Live conversation evidence

The `chat-turn-stream` Plot sends ordered committed replies through the shared
Chat Face for graphical and spoken Masks. Run the deterministic owner Face
checks with `cargo xtask check owner-face`.

## Selected-speaker run for #7407

The native `live_mask_plays_two_replies_on_selected_speaker_in_one_wake` proof
ran at `1e877df854` with controlled recognition input, Forebrain's Ollama,
and the selected USB speaker on Motherbrain at 49% volume (−19 dB).
The test dispatched both questions through the current acknowledged Chat
action within one Wake and verified the canonical name property independently.

| Reply acknowledged by the audio path | PCM frames | Reported underruns | Submission to playback acknowledgement |
| --- | ---: | ---: | ---: |
| “Pete Oakesworth.” | 58,582 | 0 | 2.05 s |
| “I am currently awake and available to assist you.” | 130,989 | 0 | 3.49 s |

Acknowledgement includes playback. These measurements do not establish
time to first audible speech. The proof supplied the second recognized
question after the first reply completed. Physical microphone continuity,
in-room listening, and the standing owner's ambient clock were outside
this run.

## Nonblocking delivery rerun

At `00329239aa`, the same USB speaker proof queued each committed sentence
for its speech worker. The controlled follow-up entered on the committed
turn closure while the first reply was still awaiting playback
acknowledgement.

| Turn | Question submission to sentence committed | Question submission to playback acknowledgement |
| --- | ---: | ---: |
| Name | 244 ms | 1.81 s |
| Follow-up | 283 ms | 4.49 s |

Both replies played in order with zero reported underruns. The follow-up
acknowledgement includes time spent queued behind the first reply.

## Three sentences and a distinct follow-up

The selected-speaker test asks for three specific sentences and checks that
each is independently acknowledged, in order. The first run played all three
without reported underruns, then exposed a replay of the earlier request in
the follow-up. With the Plot's current-message instruction, the selected
speaker test acknowledged all three sentences and the distinct reply
“Yes, I am awake and ready to respond.” The graphical follow-up proof also
passed. Two other cases in that batch timed out at Ollama discovery over the
SSH tunnel before they could start conversation.
