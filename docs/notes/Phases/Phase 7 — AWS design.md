---
phase: 7
status: not-started
started:
finished:
---

# Phase 7 — AWS design

**Goal:** Terraform modules in `infra/aws/`, `terraform test`, mocked plan in CI. Designed and validated, not deployed.

**Done when:** Checkov passes and the plan lists every resource without real credentials.

## Tasks

- [ ] `network`: multi-AZ VPC, private subnets, VPC endpoints (S3, ECR, KMS); AZs as variables
- [ ] `security`: least-privilege IAM, KMS CMKs, CloudTrail to encrypted bucket
- [ ] `storage`: S3 with KMS, versioning, public access blocked, access logging, Object Lock
- [ ] `database`: RDS PostgreSQL (or Aurora) Multi-AZ, KMS-encrypted, in private subnets, automated backups + PITR, deletion protection; **RDS Proxy** with IAM auth and the DB secret in Secrets Manager (`manage_master_user_password`); security groups: ECS tasks → proxy → DB only
- [ ] `compute`: ECS Fargate running the same image from ECR
- [ ] `edge`: CloudFront + ALB + WAF managed rules
- [ ] `monitoring`: CloudWatch alarms mirroring Layer 1 SLOs
- [ ] `dr`: AWS Backup plan with cross-region copy + failover runbook
- [ ] `terraform test` with `mock_provider`; plan with dummy credentials posted as PR comment

## Surprises / notes

