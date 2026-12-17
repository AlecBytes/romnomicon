# 0013 Public Beta and demo distribution

**Status** Accepted. Retrospective record.

## Context

Desktop releases and the browser demo have separate publication paths and distribution material.

## Decision and consequences

### Public Beta uses numeric tags and GitHub pre-releases (#68)

Keep existing asset URLs and version history. The owner decides when beta ends.

[Manual publication](../DISTRIBUTION.md#manual-publication).

### Public distribution replaces the former library export and card-derived defaults (#51)

Generate synthetic demo fixtures and local covers. Keep the previous console logos in the checkout and the original MinUI images in local app data, subject to [rights review](../DESKTOP_ARTWORK.md). Use original generic device icons in the browser and isolated Windows candidate. All builds use pinned generic MinUI defaults underneath local artwork. Use new menu tiles and sample maps. Only No-Intro ships. Local DATs are opt-in.

[Demo](../DEMO_DATA.md), [data](../REFERENCE_DATA.md).

### The demo publishes to a separate public site repository

The application repository is public. The Pages repository contains only the site, its README and browser distribution materials at the deployed revision. The workflow publishes a verified static build and corresponding source to the public `AlecBytes/romnomicon-demo` repository with a site-scoped deploy key. It preserves the existing README and never force-pushes. Desktop release checks are separate. The earlier manual-only deployment described in the decision index was superseded by the current workflow, which runs on pushes to `main` and supports manual redeploys. [Workflow](../../.github/workflows/deploy-demo.yml).

[Deployment](../DEPLOYMENT.md), issue #14.

### The portfolio serves the demo by proxy at `www.alecbytes.com/romnomicon-demo`

Issue #15 keeps the existing Squarespace DNS and the Vercel-hosted portfolio. Next.js external rewrites in AlecBytes/portfolio proxy the GitHub Pages deployment, and one build serves both addresses through the shared base href `/romnomicon-demo/`. There is no custom Pages domain, iframe or second frontend, and the portfolio needs no rebuild for demo updates.

[Deployment](../DEPLOYMENT.md).
