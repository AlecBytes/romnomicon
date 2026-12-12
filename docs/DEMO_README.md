# ROMnomicon

*The Grimoire of Retro Gaming*

I bought several Miyoo Mini Plus and Miyoo Mini Flip handhelds as Christmas gifts and wanted to make them simple and easy to use, each with a carefully curated selection of games.

After manually trying several firmware options, operating systems and frontends, and repeatedly copying ROMs between SD cards, I decided to build an application to manage my growing collection of cards. What started as a small utility quickly grew into a tool for managing ROM libraries, curated game lists, handheld firmware installation, artwork, BIOS files, save backups and more.

ROMnomicon is a Windows desktop application designed to make maintaining retro gaming handhelds easier, especially when you manage multiple devices or share them with your family.

## Try the demo

**[Launch the interactive web demo](https://www.alecbytes.com/romnomicon-demo)**

The demo runs the same Angular interface as the desktop application, using a simulated ROM library, handhelds and SD cards. Explore the app and try its workflows without installing anything.

- All file operations are simulated; the demo does not access your local files or SD cards.
- Changes are temporary and reset when you refresh the page.
- Designed for desktop-sized screens. On a phone, landscape orientation is recommended.
- The demo is automatically updated from the desktop application's source repository after successful CI checks.

## Application walkthrough

A video walkthrough of the desktop application is coming soon.

<!-- Replace VIDEO_ID with the YouTube video ID, then remove the coming-soon text and uncomment:
[![Watch the ROMnomicon walkthrough](https://img.youtube.com/vi/VIDEO_ID/hqdefault.jpg)](https://www.youtube.com/watch?v=VIDEO_ID)
-->

## Features

| Feature | Description |
| --- | --- |
| Managed ROM library | Import, organize, identify, deduplicate and verify games while preserving your original files. |
| ROM identification | Identify supported cartridge and disc games offline using file hashes and bundled No-Intro and Redump reference data. |
| Curated ROM lists | Build reusable game selections for different handhelds, gamers or storage capacities. |
| SD card management | Register cards, associate them with handhelds and firmware, track storage and assign default ROM lists. |
| Compare and transfer | Compare libraries, lists, folders and SD cards; preview and copy missing games with verified transfers and disc dependencies. |
| Firmware installation | Install and configure MinUI on supported Miyoo Mini Plus and Mini Flip cards, including tools, collections, boot logos and shortcuts. |
| Artwork management | Import existing artwork or retrieve it through Libretro and ScreenScraper. |
| BIOS management | Identify BIOS files by hash and copy required files to supported firmware layouts. |
| Gamer profiles and save backups | Keep each player's progress separate, maintain versioned save and save-state history, and restore or export backups. |
| Card maintenance | Review removal of unlisted games and safely eject cards. |
| Retro themes | Personalize the interface with pixel-styled themes and configurable navigation. |

## Technology stack

| Technology | Why it was chosen |
| --- | --- |
| Angular 21 & TypeScript | A structured, strongly typed frontend shared by the desktop app and web demo. |
| Tauri 2 | A lightweight native desktop shell that uses the system webview rather than bundling a separate browser engine. |
| Rust | Native performance and memory safety for filesystem operations, ROM hashing and verified file transfers. |
| SQLite | Fast, local, transactional storage for a portable ROM library and its metadata, without a database server. |
| GitHub Actions & GitHub Pages | Automated validation, builds and publishing of the browser demo. |

The frontend communicates through a shared, typed backend interface. The desktop application uses a native Rust backend, while the demo uses an in-memory browser implementation. This allows the same interface to run in both environments without requiring a server for the demo.

## About this repository

This repository hosts the public web demo, not the desktop application's source code.

ROMnomicon is an independent project and is not affiliated with Miyoo, Nintendo, or other console and game publishers. The application does not distribute ROM or BIOS files; users supply their own. Game and system names and artwork belong to their respective owners.

Created by [AlecBytes](https://www.alecbytes.com).
