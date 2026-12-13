# Web demo deployment

The [portfolio demo](https://www.alecbytes.com/romnomicon-demo) proxies the
[GitHub Pages origin](https://alecbytes.github.io/romnomicon-demo/) under
`/romnomicon-demo/`. Keep both rewrites in the portfolio unchanged. The public
repository is `AlecBytes/romnomicon-demo`. Its existing README is preserved
byte for byte. The [public application repository](https://github.com/AlecBytes/romnomicon) contains desktop inputs that are excluded from the web build. Desktop releases follow a separate process.

## Review and deploy

1. Review the browser changes and the exact digests in `scripts/web-files.json`.
   New files are excluded by default. The manifest covers the web inputs after
   normalizing line endings and projecting Angular and npm configuration to the
   demo. Review any new dependency, asset or seed before changing its digest.
   Exclude `Imgs/logos/` and `core/minui-defaults/` from both web outputs. The browser uses original
   demo pictograms, fictional covers, real system names and the shared themes.
2. From a clean checkout run `npm ci`, `npm test` and `npm run test:e2e`.
   For an isolated rehearsal run `python scripts/web_demo.py --export <new-folder>`
   outside the repo. In that folder run `npm ci` and
   `npm run build:demo -- --base-href /romnomicon-demo/`. From the checkout run
   `python scripts/verify-demo.py <new-folder>/dist/romnomicon-demo/browser`.
   The exported source includes [rebuild instructions](WEB_SOURCE.md).
3. After review, dispatch `Deploy web demo` on main with its full 40-character
   SHA as `revision`. There is no push trigger. The job tests the app and the
   isolated build, checks every archive entry, notices and output paths, then
   commits the verified site to gh-pages using the existing deploy key. No
   desktop license inventory or Rust build is needed for this workflow.
4. Verify `REVISION.txt`, the banner downloads, artwork, navigation, search,
   details and reset on both hosts. Allow for CDN propagation. The public README
   lives on gh-pages. Preserve it when replacing the site.

## Recovery

If publication must stop, disable the workflow and use a forward commit with
only the holding page, README and .nojekyll. For a regression, fix or revert
the responsible source change and revalidate a new reviewed main revision.
Never force-push a deployment. A failed post-deployment smoke test may require
a new deployment. The workflow does not rewrite published history.
