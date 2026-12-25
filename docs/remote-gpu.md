# Rented GPUs: Higgsfield and Google Colab

Assessed in December 2026 from public pages and Higgsfield's read-only price list. **Nothing was rented, uploaded
or run, and Bang On Pro has no feature that does.** Prices and rules change; look again before relying on them.

## What would a remote GPU be for?

Not for editing. Decoding, compositing, grading, export and speech recognition run on this computer. It could help with:

- a language model too large for this computer, for the assistant through OpenCode;
- generating or upscaling pictures and video, which Bang On Pro does not do itself.

Both mean sending frames or footage to somebody else's computer.

## Higgsfield

| | |
|---|---|
| What exists | GPUs rented by the hour from a chat with Higgsfield's connector, or its website |
| Price read on 25 December 2026 | per GPU and hour: L40S 71 credits, RTX PRO 6000 98, H100 120, H200 134, B200 176, B300 197 |
| Free part | none found; rentals use up credits, also while a box stands idle |
| From an editor | no public API for *rentals* found; its public API sells single generations and has a balance of its own |
| Not found out | SSH, reachable ports, storage, deletion of data; sources disagree on how finely it bills |

**Verdict:** feasible by hand, for generated clips that you then import. Not suitable as a backend of the editor until
there is a documented API for rentals and a statement about what happens to uploaded footage.

## Google Colab

| | |
|---|---|
| What exists | official notebooks, an [MCP server](https://developers.googleblog.com/en/announcing-the-colab-mcp-server-connect-any-ai-agent-to-google-colab/) for agents and a [command-line tool](https://developers.googleblog.com/introducing-the-google-colab-cli/) that runs a local script on a GPU and fetches the result |
| Free part | yes, without any promise of a GPU; sessions may end at any time |
| Needs paid compute units | remote control such as SSH, working mainly through a web UI instead of the notebook, background execution ([FAQ](https://research.google.com/colaboratory/faq.html)) |
| Not allowed at all | serving files or web services unrelated to interactive work, and going around its limits |

**Verdict:** feasible for single jobs you start yourself, such as upscaling one clip with the command-line tool. Using a free
notebook as a permanent model server for the assistant goes against its rules, so we will not build that.

## On this computer instead

| For | Use |
|---|---|
| Words and rough cuts | built in, offline after the model is downloaded |
| The assistant | OpenCode with Ollama, LM Studio or llama.cpp ([ai-assistant.md](ai-assistant.md)) |
| Another computer of yours with a GPU | run the model server there and add its address to OpenCode's configuration. It is then not shown as "on this computer", because it is not |

## Before anything paid is ever added

Your go-ahead for each rental with its hourly price, a spending limit, a stop that also works after a crash, a list of exactly
which files leave the computer, and proof that they are deleted.

Sources: Higgsfield's [GPU page](https://higgsfield.ai/blog/higgsfield-gpu-harness) and [prices](https://higgsfield.ai/pricing.md),
a [third-party review](https://aliteq.com/higgsfield-gpu-rental), and the Google pages linked above, all read through a search
engine's summaries, not in full; the prices come from Higgsfield's connector itself.
