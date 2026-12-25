# The AI assistant

How it is built is in [architecture.md](architecture.md) §7.1. This page is about using it.

## AI apps

| App | Where it runs | Sign-in |
|---|---|---|
| Claude Code, Codex, Antigravity CLI | the company's servers, on your plan | in the app itself |
| OpenCode | the model you choose: on this computer, or hosted | none for local models; `opencode auth login` for hosted ones |

Changing the app keeps the conversation: it is ours, not the app's, and goes along with each request.

### OpenCode and models on this computer

1. Install [OpenCode](https://opencode.ai/docs/) 1.19 or a later 1.x version. Version 2 is refused for now: it
   writes permissions in another way, and the limits below have not been checked with it.
2. Start a model server: Ollama (port 11434), LM Studio (1234) or llama.cpp (8080, started with tools
   enabled). Models that say they can't use tools are left out. Others that OpenCode already knows from
   your own configuration are offered too.
3. Give the model room. Our instructions and tools alone take about 6,000 to 7,000 tokens, before any words or
   pictures, so aim for 24,000 or more; Ollama's own OpenCode page recommends 64,000. Ollama often
   loads models with much less (`OLLAMA_CONTEXT_LENGTH`), and then forgets your request without saying so. The model
   menu warns when it can see that.
4. Press **Change**, **Check again**, use OpenCode, and choose the model. There is no "Automatic": OpenCode would
   take a hosted model by itself, and your footage would go there.

What OpenCode gets: the editor's tools and nothing else (every other tool is denied by its permissions), a
home folder of its own, and from your set-up only the model providers. Your other MCP servers, plugins and
global instructions are not loaded. A key written into OpenCode's configuration file is not taken over;
use `opencode auth login`. Nothing is written to OpenCode's history.

| It says | What to do |
|---|---|
| … is not answering at … | The model server is not running. Nothing was sent elsewhere. |
| wrote its edits as text | The model can't use tools well. Take another one. |
| ran out of room | Raise the context length. |

After a problem you can try again or choose another connected AI app. It never changes by itself.

Small local models make weak editors. Expect them to manage "cut from 0:10 to 0:14", not a whole vlog.

## Edit, Show me first, Just talk

- **Edit** changes the timeline at once; *Undo all of this* takes a request back.
- **Show me first** makes the edit, takes it off again and lists what it changes. *Show the changes* puts
  that very edit on the timeline to look at; *Apply* keeps it. Any other edit you make ends the
  offer. Motion graphics can't be shown first and are only described. If you edit while it works, the
  two can't be told apart, and the changes stay as separate undo steps.
- **Just talk** switches off every tool that changes something.

In the first two, a plain question ("Is the middle too slow?") or "don't change anything" is answered with
those tools switched off as well, and *Make these changes* carries on from the answer. This is told from
English words; in other languages it is left to the model, so use *Just talk*.

## Memory

**Memory** in the panel lists what it keeps in mind, to correct or have forgotten.

- *For all your videos*: a file in the app's data folder (`assistant-memory.json`).
- *Only for this project*: in the project file, and in no other project.

Something gets in when you write it there, when you send "Remember that …" (which asks no AI), when you
agree to a suggestion of the assistant, or when you turn down a suggested sound, which is kept for that project
only. Each request takes along the notes that fit it best (4,000 characters), the newest talk (8,000) and older talk about
the same thing (2,000). It all goes to the AI app you use.

The conversation and project notes are saved with the project: whoever gets the file gets them. Forgetting a note
does not change auto-saves and copies made before.

## Colour

The assistant uses the same *Color Grading* effect as the Color workspace, so its grade can be changed or
taken off there, and the footage is not touched. `color.measure` and `color.grade` do the same from a script:

```sh
filmcraft-cli --project a.fcproj --save exec color.grade all=true 'set={"exposure":0.4,"saturation":110}'
```

`all` means the footage on V1. Works: Basic Correction, Creative with its looks, Vignette, HSL, matching to
another shot (`lumetri.applyMatch`), and curves and wheels through `effects.setParam`. Not from the
assistant: LUT files (choose them yourself in the Color workspace) and automatic shot matching across a
whole timeline in one step. Grading controls with keyframes are refused, not flattened.

## Sound effects

The assistant reads where something happens in the picture, whether somebody speaks there and what is heard
already (`sounds.moments`), and suggests sounds with a reason each. Refused before you see them: a sound with no
moment, a strong one over speech, two of the same in a row, two within 0.7 s, more than one in four seconds overall.
Accepted ones are put exactly on their moment. You take out what you don't want, set the level, and add the rest.
Only built-in sounds and those in the folder you chose are used.

It cannot hear. Built-in sounds have descriptions; your own are judged by file name. It sees visual events only
where the timeline has them (cuts, graphics, transitions, markers): put a marker where something happens
*within* a shot. Listen before you publish.
