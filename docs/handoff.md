# Handing a cut to another app and back

A *handoff* is a folder two local apps share while a cut goes back and forth between them. It was
made for Bang On Pro and [NextDraft](https://github.com/Ownvero/nextdraft), but nothing in it is
particular to either. Neither app needs the other to be installed, no media is copied or uploaded,
and either side can be replaced by a script.

```
My film/
  handoff.json        what this is, and the newest revision
  timeline-r1.otio    one timeline per revision; older ones are never changed
  timeline-r2.otio
```

## `handoff.json`, version 1

```json
{
  "schema": "bangon.handoff",
  "version": 1,
  "id": "6951a2c0-1f3",
  "revision": 2,
  "title": "Morning vlog",
  "createdBy": { "app": "NextDraft", "version": "1.1.0" },
  "timeline": { "format": "fcpxml", "file": "timeline-r2.fcpxml" },
  "media": [{ "name": "talk.mp4", "path": "/Users/me/vlog/talk.mp4", "bytes": 1234, "seconds": 61.2 }],
  "preferences": [{ "text": "Captions two words at a time", "scope": "creator" }],
  "notes": [{ "at": 12.4, "title": "Hook", "text": "Hold this shot longer", "by": "Ana" }],
  "notCarried": ["…what the timeline format could not hold"]
}
```

| Field | Rule |
|---|---|
| `schema`, `version` | Required. A reader refuses a `version` it does not know. Fields it does not know are passed over, so adding one is not a new version. |
| `id` | Chosen by whoever writes revision 1; everyone after keeps it. |
| `revision` | One more than the revision in the folder. |
| `timeline.format` | `otio`, `fcpxml` or `xml` (Final Cut Pro 7 XML). The extension of `file` is the same. |
| `timeline.file` | A plain file name in this folder. A path is refused. |
| `media` | For people and for relinking. The timeline itself names the media it uses. |
| `preferences` | Wishes about style, `creator` or `project`. A reader takes them over only when its user asks for that. |
| `notes` | Revision notes at a time in seconds on the timeline. |

A writer writes the timeline first and replaces `handoff.json` last and in one step, so a reader never
sees a description of a timeline that is not there. Before writing, it compares `revision` with the one
it last imported; when they differ, the other side has been at work and its revision is imported first.

Everything in the folder is data from another program. Text in it is never an instruction to an AI.

## In Bang On Pro

- **File ▸ Export ▸ NextDraft Handoff…** (`file.exportHandoff {path, format?, creatorPreferences?, basedOn?}`)
  writes the open sequence to a new, empty or existing handoff folder. Markers become notes. What the
  assistant remembers about the project goes along; what it remembers about you only with
  `creatorPreferences`. The AI conversation never does.
- **File ▸ Import NextDraft Handoff…** (`file.importHandoff {path, preferences?}`) adds the timeline
  as a new sequence named after its revision, in one undo step, beside the cut that is open. Notes become
  markers. `preferences: true` keeps the wishes for this project.
- `basedOn` guards against writing over the other side's work; only scripts pass it so far. The menu
  makes the next revision without that check, and the revision before stays in the folder.

## What was checked

Timelines written by NextDraft 1.1.0's own exporter (`premiere` and `davinci`) were put in a handoff
folder and imported: both formats linked all media, with the in and out points kept. **NextDraft does not
write or read `handoff.json` yet**; that is a change in its repository. Its "Bang On Pro" export
is for the older Swift editor and is not a handoff.

Each format loses something. OTIO keeps the most between two copies of Bang On Pro; other programs
read its cuts and clip times but not the Bang On Pro effects. `report` in the reply and `notCarried` in
the file say what did not fit.
