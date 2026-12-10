# Third-party notices

Bang On Pro uses the [MIT License](LICENSE) with the existing Bang On Entertainment copyright notice.
There are no Swift Package Manager dependencies. The app links Apple system frameworks, including
SwiftUI, AppKit, AVFoundation, and Vision, which ship with macOS.

## Bundled assets

- `Resources/AppIcon.icns` and `Resources/AppIcon.png` are the existing repository artwork.
- The 30 WAV files from the original `Sounds/` directory are excluded from the release tree and installation.
  Repository history and file metadata did not establish their provenance. No CC0 or ownership claim
  is made for those files. The editor can index user-selected SFX folders and reference existing sounds.

## HyperFrames preview runtime

The application built by `scripts/make-app.sh` includes `hyperframe.runtime.iife.js` from the
[`hyperframes@0.9.67` npm package](https://www.npmjs.com/package/hyperframes/v/0.9.67), Apache-2.0.
The source archive provides the packaging script and license texts. The script verifies the package
and runtime digests before copying the runtime into the app bundle. The HyperFrames CLI is installed
separately when used for graphics authoring and rendering.

The runtime includes [`@chenglou/pretext` 0.0.5](https://www.npmjs.com/package/@chenglou/pretext/v/0.0.5)
under MIT and Unicode data under Unicode License v3. The [notices included with the local build](Resources/Notices)
contain the upstream Apache-2.0, MIT, and Unicode terms. The CycloneDX [SBOM](sbom.cdx.json) identifies
the application and these runtime components.

## External tools (not bundled)

Bang On Pro calls tools you install yourself; their licences apply to your installation:
FFmpeg (LGPL or GPL depending on build options), whisper.cpp (MIT) and separately obtained
models under the terms of their distributors, the HyperFrames CLI (Apache-2.0), and AI CLIs
under their respective license and service terms. Pexels stock media and optional Higgsfield
Cloud GPU services have separate terms.
