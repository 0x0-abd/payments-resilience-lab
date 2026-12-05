---
phase: 5
status: not-started
started:
finished:
---

# Phase 5 — Resilience and evidence

**Goal:** SeaweedFS + Velero with Object Lock, scripted DR drill, staged incident + postmortem, runbooks, control matrix.

**Done when:** `dr-drill-report.md` shows measured RTO and every control-matrix row links to evidence.

## Tasks

- [ ] Confirm [[SeaweedFS chart details]]; one manual backup + restore first (why SeaweedFS: [[SeaweedFS over MinIO]])
- [ ] Velero BackupStorageLocation on SeaweedFS; bucket with Object Lock
- [ ] Evidence: delete attempt on a locked object is refused
- [ ] CNPG backups to SeaweedFS
- [ ] Failover experiment: scale CNPG to 2 instances, delete the primary pod, measure time until writes work again, scale back to 1
- [ ] Scripted DR drill measuring RTO / RPO → `compliance/dr-drill-report.md`
- [ ] Staged incident + postmortem with DORA classification
- [ ] Runbooks, one per alert
- [ ] `control-matrix.md`, `asset-inventory.md`, `third-parties.md`

## Surprises / notes

