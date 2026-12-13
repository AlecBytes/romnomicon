# ROMnomicon interactive demo

This archive is the preferred source for the browser build identified by
`REVISION.txt`. It includes the shared Angular application, simulated backend,
two layout/catalogue JSON files, fictional data, build tools and reviewed assets.
No desktop program, private logo pack or card images are required.

## Rebuild

Extract into an empty directory. With Node 22, npm and Python 3.11 or newer on
PATH, run `npm ci` followed by `npm run build:demo -- --base-href /romnomicon-demo/`.
Serve `dist/romnomicon-demo/browser/` under `/romnomicon-demo/` on a static host.
For local development run `npm run start:demo` and open http://localhost:4300/romnomicon/.
Use `npm exec -- ng build --configuration demo` for a modified build without
distribution checks. The file digests in scripts/web-files.json describe the
reviewed originals. Update changed entries after reviewing your modifications.
The shared npm lock includes development tools and unused desktop dependencies.
Only browser dependencies go into the site build.

## Credits and rights

ROMnomicon by AlecBytes. The application, original ROMnomicon wordmarks and book
illustrations, synthetic demo catalogue, geometric covers, simulated MinUI previews
and generic device pictograms are distributed under GPL-3.0-only. The icons use
original pixel drawings and the covers use original geometric patterns. Their
generators are included. Python Pillow is optional for artwork regeneration.

Silkscreen is distributed under SIL OFL 1.1. The NES.css-derived control and
panel borders retain the MIT license. Sweetie 16 palette by GrafxKid
(https://lospec.com/palette-list/sweetie-16). Third-party software retains its
own licenses. See the full texts in NOTICES.txt on the demo site.

Console and firmware names describe supported systems. ROMnomicon is independent
and is not endorsed by the respective manufacturers or publishers. This build
contains no publisher box art, original manufacturer logos, ROMs, BIOS or firmware.
