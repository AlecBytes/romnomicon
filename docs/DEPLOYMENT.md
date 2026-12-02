# Web demo deployment

The public web demo is at **https://alecbytes.github.io/romnomicon-demo/**. GitHub Pages paths follow the site repository's name and are case-sensitive.

## How it works

- This repository stays private. `.github/workflows/deploy-demo.yml` publishes only the built static demo to the public site repository [AlecBytes/romnomicon-demo](https://github.com/AlecBytes/romnomicon-demo). The owner chose this on 2026-12-01, because GitHub Pages cannot publish from a private repository on the free plan.
- **Triggers:** every push to `main` (merged pull requests) and manual runs.
- **Validation first:** the workflow calls `ci.yml`, which runs the boundary and contract checks, unit tests, both builds, the Playwright browser tests and the Windows Rust tests. If any job fails, nothing is published and the last good deployment stays live. Pull requests run `ci.yml` but never publish.
- **The publish job:**
  - builds with `npm run build:demo -- --base-href /romnomicon-demo/`;
  - refuses to continue if source maps are present;
  - writes `version.json` with the deployed commit;
  - force-pushes a single commit with only the site files to the `gh-pages` branch of the site repository.

  The site repository therefore never contains source code or history. GitHub Pages serves `gh-pages` (branch source, root folder, HTTPS enforced) with a `.nojekyll` marker.
- **Live check:** the workflow then polls the live `version.json` until it reports the deployed commit, and checks that the page, the bundle, the stylesheet and a system logo load. It fails if the site does not update within 10 minutes.
- **Concurrency:** deployments run one at a time; a newer run waits rather than interrupting a publish.
- **No paid hosting.** The workflow uses GitHub-hosted runners and Pages only.

## Check a deployment

- **Logs:** Actions → **Deploy web demo** in this repository. The **Validate** jobs show the checks, and **Build and publish the demo** shows the published commit and the live check.
- **Live version:** open https://alecbytes.github.io/romnomicon-demo/version.json. Its `commit` is the deployed commit of this repository.
- **Pages build:** the site repository's Actions tab shows GitHub's `pages build and deployment` run for each push to `gh-pages`.

## Redeploy or roll back

- **Redeploy the latest `main`:** Actions → **Deploy web demo** → **Run workflow**, leaving **ref** empty.
- **Roll back to a known-good revision:** run the workflow with **ref** set to that commit SHA or tag. It validates and deploys that revision. The next push to `main` deploys `main` again, so revert or fix the problem on `main` to keep the rollback.
- **A failed run changes nothing.** Fix the cause and push, or run the workflow again.

## Owner-only setup (already done)

| Item | Where | Notes |
| --- | --- | --- |
| Public site repository | `AlecBytes/romnomicon-demo` | Created by the owner. Holds only the `gh-pages` deployment. |
| Deploy key | Site repository → Settings → Deploy keys → "romnomicon CI deploy" (write access) | An SSH key that can write only to the site repository. |
| `DEMO_DEPLOY_KEY` secret | This repository → Settings → Secrets and variables → Actions | The deploy key's private half. The local copy was deleted after upload. |
| GitHub Pages | Site repository → Settings → Pages: branch `gh-pages`, folder `/` | HTTPS is enforced. |

To rotate the key:

1. Generate a new ed25519 key without a passphrase.
2. Replace the deploy key on the site repository.
3. Update `DEMO_DEPLOY_KEY`.
4. Delete the local key files.
5. Run the workflow manually to confirm the new key works.

Renaming the site repository changes the Pages path. If you rename it, update `SITE_REPOSITORY`, `SITE_URL` and `BASE_HREF` in the workflow, and this page, in the same change. A custom domain such as `alecbytes.com/romnomicon/` is issue #15.
