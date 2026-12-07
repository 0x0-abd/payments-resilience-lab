---
tags: [learning, ci-cd, security, supply-chain]
phase: 3
related: "[[CI-CD toolchain]], [[Phase 3 — CI-CD]]"
---

# Image signing and supply chain

How our container images get from CI to a cluster, why they're signed, how "keyless" signing works, and what to do when something goes wrong. Decision: [[CI-CD toolchain]] (registry GHCR, keyless cosign). Mapped to PCI-DSS Req 6 (secure software development) and DORA's ICT risk management (Art. 9, protection; Art. 28, third-party risk).

## 1. Registries

A **container registry** stores images, like a package repository for containers. Docker Hub is the best known; **GHCR** (`ghcr.io`) is GitHub's.

So far our images only lived on the laptop: `make build` creates one, `make import` copies it into the k3d nodes. A CI runner is a throwaway machine, so an image built there disappears when the job ends, unless it's pushed somewhere.

- **Name:** `ghcr.io/0x0-abd/payments-api:<commit>`. The tag is the git commit, never `latest`, so every image traces back to exact source.
- **Tag vs digest:** a **tag** (`:abc123`) is a movable label. A **digest** (`@sha256:9f2c…`) is the hash of the image's content: change one byte and the digest changes. Signatures are made over the **digest**, never the tag.
- **Login without a stored secret:** each workflow run gets a short-lived `GITHUB_TOKEN` with only the permissions the workflow declares (`packages: write`). It expires when the run ends.
- **Only `develop` pushes.** Pull requests build and scan, but don't publish. The registry only holds reviewed code.
- **Build once, deploy that:** the image that passed the tests is the one that ships. Rebuilding "the same code" elsewhere can differ (new base image, new dependency release).

## 2. Why sign images

A tag is just a label: **anyone who can push to the registry can put a different image behind it**, whether through a stolen token, a compromised laptop or a malicious insider. Then the next deploy runs their code.

A **signature** is a cryptographic stamp: "this exact digest was produced by *this* pipeline". Before deploying you **verify** it. A swapped image has a different digest, and verification fails.

This is **software supply-chain security**, protecting how software is built and shipped, not just the code itself. Real cases interviewers mention:
- **SolarWinds (2020):** attackers changed the build system, so signed, official updates contained a backdoor. The lesson: protect the *build*, not just the source.
- **Codecov (2021):** a modified CI script sent environment variables (secrets) from thousands of customers' CI runs to the attackers.
- **tj-actions/changed-files (2025):** a popular GitHub Action was altered to print CI secrets into build logs, which are public for public repos. The lessons: pin actions to a commit hash, and keep secrets out of CI.

## 3. Two ways to sign with cosign

[cosign](https://github.com/sigstore/cosign) (from the Sigstore project) signs images and stores the signature in the registry, next to the image.

### With a key pair (not chosen)

```
you generate:  private key (signs)  +  public key (verifies)
private key → GitHub secret → CI signs with it
```

- **Simple to understand.**
- **A long-lived secret to protect.** If it leaks, anyone can sign anything as us, and every signature ever made becomes untrustworthy until the key is rotated and all images re-signed. You'd also need key storage, rotation and access audit: real key management (in production, a KMS or HSM).

### Keyless (chosen)

```
1. The CI job asks GitHub for an identity token (OIDC), signed by GitHub, saying:
      repo 0x0-abd/payments-resilience-lab · workflow .github/workflows/ci.yml
      · ref refs/heads/develop · commit abc123
2. cosign creates a throwaway key pair and sends the public key + token to
   Fulcio (Sigstore's certificate authority).
   Fulcio checks the token and issues a certificate valid for ~10 minutes:
      "this public key belongs to workflow ci.yml in that repo, on develop"
3. cosign signs the image digest, records the signature + certificate in
   Rekor (Sigstore's public, append-only transparency log),
   stores the signature in GHCR next to the image,
   and throws the private key away.
```

- **No secret exists to steal.** The private key lives for seconds, in memory.
- **Identity, not key:** trust is "signed by *this workflow* in *this repo* on *this branch*", which is exactly the property we care about.
- **Tamper-evident:** every signature is in Rekor, so you can list all signatures ever made for your identity, and spot one you didn't expect.
- **What becomes public:** repo name, workflow path, branch, commit and time. All already public because the repo is. No code, no secrets.
- **Cost:** free. Sigstore is a public-good service (Linux Foundation / OpenSSF).
- **Requirement:** the job needs `permissions: id-token: write`, and only the signing job gets it.

## 4. Verifying

"Accept this image only if it was signed by our CI workflow on `develop`":

```bash
cosign verify ghcr.io/0x0-abd/payments-api:abc123 \
  --certificate-identity-regexp '^https://github.com/0x0-abd/payments-resilience-lab/\.github/workflows/ci\.yml@refs/heads/develop$' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

- **Passes:** the digest matches, the certificate names our workflow, and the Rekor entry exists.
- **Fails:** someone else signed it, nobody signed it, or the image content changed.
- **Always pin both** the identity and the issuer. Checking only "is it signed?" accepts a signature from *anyone's* workflow.
- **Optional for Phase 4:** a Kyverno `verifyImages` policy runs this check when a pod is created, so the cluster refuses unsigned images. That would mean deploying from GHCR instead of `k3d image import`; it's undecided.

### SBOM attestation

An **SBOM** (Software Bill of Materials, made by Syft) lists every package inside the image: OS packages and Rust crates, with versions. We attach it to the image as a signed **attestation** (`cosign attest`), so "what's inside" is signed by the same identity.

When a new CVE is announced, the question "are we affected?" becomes a search through the SBOMs, not a rebuild. Verify it with `cosign verify-attestation --type spdxjson …` (same identity flags).

## 5. What it does NOT protect against

- **A bad commit that passes review and gets merged.** CI will build it and sign it honestly. A signature proves *where* the image came from, not that the code is good. That's what review, tests and scanners are for.
- **A compromised workflow or action.** If a malicious change to `ci.yml`, or to an action we use, runs on `develop`, its images get valid signatures. Mitigations:
  - branch protection (changes only via reviewed PRs);
  - actions pinned to commit hashes (Renovate updates them);
  - minimal `permissions:` per job;
  - only `develop` signs.
- **Vulnerabilities in the image.** Signed and vulnerable is still vulnerable. That's Trivy's job, before signing.

## 6. Incident scenarios

How each would be noticed, and what to do. Each one would be a runbook in Phase 5 (DORA incident handling: detect, contain, eradicate, recover, report, learn).

### A. Registry token leaked; attacker pushes an image under our tag

- **Detection:** `cosign verify` fails for that tag: no signature from our workflow identity. Kyverno would refuse the pod, if the Phase 4 option is taken. GHCR's package history shows a version we didn't publish.
- **Contain:**
  - don't deploy;
  - pin deployments to known-good **digests**;
  - make the package private if needed.
- **Eradicate:**
  - delete the rogue package version;
  - revoke the leaked token: a personal access token in GitHub settings. `GITHUB_TOKEN` expires by itself after the run;
  - review who has `packages: write`.
- **Recover:** re-run the pipeline for the last good commit; verify the signature before deploying.
- **Learn:** how did the token leak? Remove long-lived tokens entirely (CI needs none).
- **Why keyless helps:** the attacker had push access, but **can't produce a signature from our workflow identity**, so the swap is caught.

### B. A malicious change reaches `develop` (compromised account, or an altered action)

- **Detection:**
  - a Rekor entry for our identity at an unexpected time or commit (monitor with Sigstore's `rekor-monitor`);
  - an unexpected `develop` commit;
  - Renovate or review noticing an action's hash changed without a release.
- **Contain:**
  - stop deploying;
  - identify affected digests (Rekor and the GHCR history list them);
  - block those digests, e.g. a Kyverno deny rule, or by deleting them.
- **Eradicate:**
  - revert the commit;
  - rotate the compromised account's credentials and require 2FA;
  - pin or replace the bad action;
  - review the workflow's `permissions`.
- **Recover:** rebuild from a clean commit; new images get new digests and signatures.
- **Report:** a signing-identity compromise affecting production would likely be a **major ICT-related incident under DORA**. The initial notification is due within **4 hours** of classifying it as major, and no later than 24 hours after becoming aware of it.
- **Learn:** required reviews, CODEOWNERS on `.github/`, and protected environments for the publish step.

### C. A secret leaks into public CI logs (the tj-actions pattern)

- **Detection:** secret scanning alerts (GitHub scans public repos), or spotting it in a log.
- **Our exposure:** by design there are **no stored secrets** (`GITHUB_TOKEN` is short-lived, signing is keyless). That's the main reason for choosing keyless.
- **If one is ever added:** rotate it at once, delete the workflow run logs, and check the provider's audit log for use.

### D. Sigstore or GHCR is down

- **Symptom:** the signing or push step fails, so the pipeline fails and nothing is published. It **fails closed**: no unsigned image ever gets published.
- **Response:** wait, or re-run later; check `status.sigstore.dev` and `githubstatus.com`.
- **Urgent production fix during an outage:** a documented break-glass procedure (sign later, record the exception). This is a DORA third-party-dependency point: Sigstore and GitHub are ICT third-party providers to note in the register of information.

### E. Signature verification starts failing for a good image

- **Likely causes:**
  - the workflow file was renamed or moved, so the identity regex no longer matches;
  - the branch name changed;
  - the image was pulled by tag after the tag was moved.
- **Response:**
  - compare the identity in the certificate (`cosign verify … --output json`) with the policy;
  - fix the policy *or* the workflow, deliberately;
  - never disable verification to "unblock".

## 7. Interview questions to expect

- **"What does a signature prove?"** The image digest was produced by our CI workflow, on our repo, on `develop`. It doesn't prove the code is safe.
- **"Why keyless?"** There's no long-lived signing key to protect, rotate or leak. Trust is tied to the workflow identity, and every signature is publicly logged.
- **"Tag vs digest?"** Tags move; digests are content hashes. Sign and deploy by digest.
- **"How would you know if someone pushed a malicious image?"** Verification fails at deploy or admission, and Rekor and the registry history show what was published.
- **"What's an SBOM for?"** Answering "are we affected by CVE-X?" in minutes, by searching the SBOMs instead of rebuilding images.
