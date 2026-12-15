# Publication status

The [source repository](https://github.com/AlecBytes/romnomicon) is public. The [interactive demo](https://www.alecbytes.com/romnomicon-demo) is live. [Windows downloads](https://github.com/AlecBytes/romnomicon/releases) include matching source and notices. The desktop [release checklist](DISTRIBUTION.md#desktop-release-checklist) is independent of web deployment.

## What is public

| Surface | Contents | Review status |
| --- | --- | --- |
| Application repository | Angular, Rust, desktop build inputs, documentation and Git history | The [tracked desktop artwork](DESKTOP_ARTWORK.md) is accessible here. Its redistribution review remains open. |
| Web demo | Synthetic library, original covers, generic device icons, real system names and shared themes | The banner links to [matching source](https://www.alecbytes.com/romnomicon-demo/SOURCE.zip) and [notices](https://www.alecbytes.com/romnomicon-demo/NOTICES.txt). Both web outputs exclude the desktop logo and MinUI packs. |
| Windows builds | Approved ZIPs are distributed through GitHub Releases | The candidate uses reviewed pictograms. Ordinary checkout builds use the original console logos and the same generic MinUI system images. Only publish verified packages after owner approval. |

## Verification on 2026-12-12

- The [deployment](https://github.com/AlecBytes/romnomicon/actions/runs/49046782841) served [revision `2e8217d`](https://github.com/AlecBytes/romnomicon/commit/2e8217d0ec0b29b0a7f3bbc752858fc349a73b20). Both the portfolio and [Pages origin](https://alecbytes.github.io/romnomicon-demo/) returned identical source and notice downloads. All 129 [manifest](../scripts/web-files.json) file digests matched. The ZIP also contained the manifest and revision marker. For the current site, check [REVISION.txt](https://www.alecbytes.com/romnomicon-demo/REVISION.txt).
- GitHub secret scanning, push protection and [private vulnerability reporting](../SECURITY.md) were enabled. The open secret alert count was zero. A negative scan cannot establish that all sensitive content has been identified.
- The earlier review covered reachable history and available hosting records. Some log archives were empty. Keep raw reports, identities and sensitive details out of public issues. Report confirmed exposure privately and rotate affected credentials promptly.

## Follow-up

| Issue | Next decision |
| --- | --- |
| [#50 - Repository and history](https://github.com/AlecBytes/romnomicon/issues/50) | Resolve flagged historical personal information, prior artwork, reference snapshots and hosted copies. Document any unavailable evidence and the disposition. Obtain separate approval for a history rewrite. |
| [#51 - Artwork](https://github.com/AlecBytes/romnomicon/issues/51) | Decide which desktop images can remain publicly distributed. The candidate excludes those originals. Console logos remain in the tree and historical revisions retain the original MinUI artwork. The [reference workflow](REFERENCE_DATA.md) already limits the bundled data to No-Intro. |
| [#52 - Desktop distribution](https://github.com/AlecBytes/romnomicon/issues/52) | Complete native and installer license and source review, verify the installer and ZIP on Windows and obtain approval of both hashes before publication. |

The reviewed [web process](DEPLOYMENT.md) builds only from selected inputs. It does not remove files from repository history or control what is visible in a checkout.
