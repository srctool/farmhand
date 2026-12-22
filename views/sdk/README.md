# Farmhand SDK (vendored)

`src/view.ts`, `rpc.ts`, `transports.ts`, `framing.ts` and `generated/api.ts` are copied unchanged from
Croft v0.8.0 (`packages/sprout/src`), Apache-2.0, headers kept. A view can only load its own files, so a
sprout carries its own copy (Croft's own `sprouts/copy-sdk.mjs` does the same). `index.ts` is Farmhand's.
To update: copy the five files from the Croft tag named in `API_VERSION`, and change nothing else.
