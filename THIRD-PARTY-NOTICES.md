# Third-party notices

ThingEdu desktop (this repository) is licensed under AGPL-3.0-only; the source is at
https://github.com/ThingEdu/thingblock-desktop (with `thingblock-editor` and `thingblock-link`).

## ThingEdges device service (bundled as a separate program)

`Contents/Resources/device-service/` holds the ThingEdges device service, a **separate program**
with its own Java runtime (Eclipse Temurin 17, GPLv2 with Classpath Exception) and the closed Rogo
SDK. The app starts it as a child process and talks to it over standard input and output and a
local HTTP port; nothing is linked into the app. Its files are listed with their SHA-256 in
`device-service/MANIFEST.sha256`; the app checks them before it starts the service. The Rogo SDK is
not covered by the AGPL and is not redistributed outside the ThingEdu team yet (pending the
product owner's and legal's decision, ADR-09).

Other bundled components keep their own licences (see their folders under `Resources/`).
