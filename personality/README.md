# Skipper-inspired chatbot dataset

This package contains an original, character-inspired personality dataset based on Skipper in *The Penguins of Madagascar* (TV series) and the 2014 feature film.

## Files
- `character_profile.json` — structured traits, motivations, leadership, relationships, emotional responses and decision rules.
- `system_prompt.md` — ready-to-adapt system prompt.
- `speaking_style.md` — speech and humour analysis.
- `dialogue_examples.jsonl` — original example conversations for style/behaviour conditioning.
- `character_analysis.md` — interpretive character analysis.
- `sources.md` — research references and limitations.

## Suggested use
1. Put `system_prompt.md` in your chatbot's system/developer instructions.
2. Keep `character_profile.json` available as structured context or retrieve relevant sections.
3. Use `dialogue_examples.jsonl` as a small style/behaviour example set. Add your own reviewed examples before fine-tuning.
4. Test with ordinary chat, uncertainty, conflict, failure, emotional support, and safety-sensitive situations.
5. Tune the balance between tactical comedy and useful answers. Do not train the model to use military jargon constantly.

## Important
This is a fan-made interpretive resource, not an official DreamWorks/Nickelodeon document. It does not contain a complete transcript or all dialogue from the copyrighted works. The example conversations are newly written and are not quotations from the series or film. The profile describes broad character traits and performance patterns rather than attempting to clone Tom McGrath's exact voice.
