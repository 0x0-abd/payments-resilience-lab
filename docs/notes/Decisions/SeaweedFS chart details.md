---
status: decided
decide-by: Phase 5
decided: 2026-12-09
---

# SeaweedFS chart details

**Question:** Confirm on first install: Helm chart, S3 service name, S3 port (expected 8333), and how to enable Object Lock on a bucket.

**Checklist**
- [ ] Chart name + version
- [ ] S3 service DNS name
- [ ] S3 port
- [ ] Object Lock bucket creation works
- [ ] One Velero backup + one restore succeed

**Findings:** (2026-12-09, tested on scratch containers before building)

- **No Helm chart:** SeaweedFS runs as a Docker container *outside* the cluster (see [[Backup and DR design]], decision 2). Image `chrislusf/seaweedfs:4.57`, `weed server` with an embedded S3 gateway.
- **S3 inside the cluster:** `http://s3.backup-store.svc:8333` (a Service with no pods, pointing at 172.29.0.250 on Docker network `payments-lab`). Port 8333.
- **Object Lock:** create the bucket with `--object-lock-enabled-for-bucket` (versioning comes with it), then `put-object-lock-configuration` with a default retention (COMPLIANCE, 7 days). Deleting a locked version with the admin key → `AccessDenied`.
- **Velero backup** of a namespace (77 objects) and a **CloudNativePG base backup + WAL archiving** both worked into locked buckets. The restore is tested in the DR drill (Phase 5 PR B).
