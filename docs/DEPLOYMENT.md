# Web demo deployment

The [portfolio demo](https://www.alecbytes.com/romnomicon-demo) proxies the
[GitHub Pages origin](https://alecbytes.github.io/romnomicon-demo/) under
`/romnomicon-demo/`. Keep both rewrites in the portfolio unchanged. The public
repository is `AlecBytes/romnomicon-demo`. Its README is
edited there directly, on the `gh-pages` branch, and deployments never change it.
The [public application repository](https://github.com/AlecBytes/romnomicon) contains desktop inputs that are excluded from the web build. Desktop releases follow a separate process.

## Automatic deployment

Every push to `main` runs `Deploy web demo`. If its checks pass, the demo updates.
If one fails, nothing is published and the last good demo stays live.

1. Shared UI code, seed data and build configuration need no extra step. The
   `CODE` list in `scripts/web_demo.py` selects them from tracked files.
   Artwork, fonts, licenses and notices are pinned by digest in
   `scripts/web-files.json`. Review the rights for a new or changed one, then
   update its entry. Until then a changed file fails the build and a new one is
   left out of the demo.
   Exclude `Imgs/logos/` and `core/minui-defaults/` from both web outputs. The browser uses original
   demo pictograms, fictional covers, real system names and the shared themes.
2. To check a change before merging, from a clean checkout run `npm ci`, `npm test` and `npm run test:e2e`.
   For an isolated rehearsal run `python scripts/web_demo.py --export <new-folder>`
   outside the repo. In that folder run `npm ci` and
   `npm run build:demo -- --base-href /romnomicon-demo/`. From the checkout run
   `python scripts/verify-demo.py <new-folder>/dist/romnomicon-demo/browser`.
   The exported source includes [rebuild instructions](WEB_SOURCE.md).
3. After a merge, the job tests the app and the isolated build, checks every archive entry, notices and output paths, then
   commits the verified site to gh-pages using the existing deploy key. If `main`
   has moved on, it leaves publishing to the newer run. To redeploy the current
   `main`, run the workflow manually. No
   desktop license inventory or Rust build is needed for this workflow.
4. The job smoke-tests both hosts. For larger changes also verify `REVISION.txt`, the banner downloads, artwork, navigation, search,
   details and reset on both hosts. Allow for CDN propagation. The public README
   lives on gh-pages. Preserve it when replacing the site.

## Recovery

If publication must stop, disable the workflow and use a forward commit with
only the holding page, README and .nojekyll. For a regression, fix or revert
the responsible source change and revalidate a new main revision.
Never force-push a deployment. A failed post-deployment smoke test may require
a new deployment. The workflow does not rewrite published history.
