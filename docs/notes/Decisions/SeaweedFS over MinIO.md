---
status: decided
decide-by: Phase 5
decided: 2026-12-04
choice: SeaweedFS
---

# SeaweedFS over MinIO (local S3)

**Question:** Which S3-compatible object store runs in k3d as the backup target for Velero and CloudNativePG, standing in for AWS S3?

**Decision: SeaweedFS**, single node, S3 gateway on port 8333, with versioning + **Object Lock** buckets for immutable backups.

Setup details to verify on first install: [[SeaweedFS chart details]].

## Requirements

1. **Free and open source**, with no account or token.
2. **Runs on a laptop:** a single node, small memory footprint, Helm-installable.
3. **Actively maintained**, with published container images.
4. **Works with Velero** (`velero-plugin-for-aws`) **and CloudNativePG backups** (Barman Cloud plugin): path-style URLs, multipart upload.
5. **Versioning + Object Lock**, so a backup can't be deleted or overwritten before its retention period ends. This is the ransomware-resilience point for DORA and mirrors S3 Object Lock / AWS Backup Vault Lock in the AWS design.

## Options compared

| Option | Licence | Laptop single node | Maintained, images published | Versioning + Object Lock | Verdict |
|---|---|---|---|---|---|
| **SeaweedFS** | Apache 2.0 | Yes, lightweight | Yes, active | Yes | **Chosen** |
| MinIO (community) | AGPL v3 | Yes | **No.** Console features removed May 2025, prebuilt images stopped Oct 2025, repository archived Feb 2026 | Yes | Rejected: no maintained images, no security fixes |
| Community rebuilds of MinIO | AGPL v3 | Yes | Unofficial, unmaintained | Yes | Rejected: unknown publishers, a supply-chain risk to defend in interview |
| Garage | AGPL v3 | Yes, very light | Yes | **No versioning or Object Lock** | Rejected: fails requirement 5 |
| RustFS | Apache 2.0 | Yes | 1.0 GA only Sept 2026 | Claims both | Rejected for now: too new to rely on for DR evidence |
| Versity S3 Gateway | Apache 2.0 | Yes | Yes | Partial, depends on backend | Rejected: niche; S3 on top of a POSIX filesystem adds a layer to explain |
| Ceph RGW via Rook | LGPL / Apache | **No:** needs several daemons and raw disks | Yes | Yes | Rejected: too heavy for a laptop, more to operate than the app itself |
| LocalStack S3 | Mixed | Yes | Yes, but needs a free account + auth token since March 2026 | Emulated | Rejected: breaks "no account", and it's an emulator, not storage |

## Why SeaweedFS

- **It's the only option that meets all five requirements today.**
- **Velero documents it as a target,** and it speaks standard S3 through `velero-plugin-for-aws` (`s3ForcePathStyle: "true"`, `s3Url: http://...:8333`).
- **Object Lock makes the evidence meaningful:** "I tried to delete a backup before its retention ended and storage refused" proves immutability, not just a setting in a config file.

## Known risks and how we handle them

- **S3 compatibility gaps:** newer AWS SDKs send checksum headers that some S3 implementations reject. If uploads fail, set `checksumAlgorithm: ""` in the Velero BackupStorageLocation and the equivalent option for Barman.
- **Object Lock maturity:** prove it with the deletion test before building the DR drill on it. If the test fails, document the gap and fall back to versioning with a lifecycle rule, stating the weaker guarantee honestly.
- **Single node, no redundancy:** acceptable for a lab. Backups and the cluster share one laptop disk, so the README says so plainly. In the AWS design, the off-site copy is AWS Backup with a cross-region copy into a vault-locked separate account.
- **Exit plan:** everything talks plain S3, so moving to RustFS (once mature) or real S3 means changing an endpoint and credentials, not code. Record it in `compliance/third-parties.md`.

## Interview lines

- "MinIO was the obvious default, but the community edition stopped shipping images and was archived, so I couldn't patch it. That's a supply-chain decision, not a preference."
- "I evaluated RustFS and chose not to depend on it yet: for DR evidence I want storage with a track record."
- "Garage was lighter, but it has no Object Lock, and immutable backups were the requirement."
