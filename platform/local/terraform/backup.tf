# Backups (Phase 5). Design: docs/notes/Decisions/Backup and DR design.md
#
#   SeaweedFS (outside the cluster, `make backup-store`)  ← where backups go
#   Barman Cloud plugin (CloudNativePG)  → database: base backups + WAL, continuously
#   Velero                               → Kubernetes objects (no volumes)
#
# Mapped to DORA Art. 12 (backup, restoration and recovery) and PCI-DSS
# Req 12.10.1 (recovery capability).

variable "backup_store_ip" {
  description = "Address of the SeaweedFS container on Docker network payments-lab (scripts/backup-store.sh)."
  type        = string
  default     = "172.29.0.250"
}

variable "backup_store_keys_file" {
  description = "S3 keys written by `make backup-store`. Empty: .secrets/backup-store/keys.json at the repo root."
  type        = string
  default     = ""
}

locals {
  backup_keys = jsondecode(file(
    var.backup_store_keys_file != "" ? var.backup_store_keys_file : "${path.module}/../../../.secrets/backup-store/keys.json"
  ))
  # In-cluster address of the store: the Service below.
  backup_store_url = "http://s3.backup-store.svc:8333"
}

# ---- the store's name inside the cluster ------------------------------------
# Pods can't resolve Docker container names. A Service with no pod selector,
# plus an EndpointSlice we write ourselves, gives an outside address a normal
# cluster name: s3.backup-store.svc → 172.29.0.250:8333. No pods run here.
resource "kubernetes_namespace_v1" "backup_store" {
  metadata {
    name = "backup-store"
    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })
    annotations = {
      description = "Name for the backup store (SeaweedFS, outside the cluster); no pods"
    }
  }
}

resource "kubernetes_service_v1" "backup_store" {
  metadata {
    name      = "s3"
    namespace = kubernetes_namespace_v1.backup_store.metadata[0].name
  }
  spec {
    port {
      name        = "s3"
      port        = 8333
      target_port = 8333
    }
  }
}

resource "kubernetes_endpoint_slice_v1" "backup_store" {
  metadata {
    name      = "s3-1"
    namespace = kubernetes_namespace_v1.backup_store.metadata[0].name
    labels = {
      # Ties this slice to the Service above.
      "kubernetes.io/service-name" = kubernetes_service_v1.backup_store.metadata[0].name
    }
  }
  address_type = "IPv4"
  endpoint {
    addresses = [var.backup_store_ip]
  }
  port {
    name         = "s3"
    port         = 8333
    protocol     = "TCP"
    app_protocol = "http" # required by the provider; S3 is HTTP
  }
}

# ---- credentials ------------------------------------------------------------
# `data_wo` is write-only: Terraform sends the key to Kubernetes but never
# stores it in its state file. Kubernetes keeps it encrypted at rest.
# To push a new key (after regenerating keys.json), bump data_wo_revision.
resource "kubernetes_secret_v1" "postgres_s3" {
  metadata {
    name      = "postgres-s3"
    namespace = kubernetes_namespace_v1.app["payments"].metadata[0].name
  }
  data_wo = {
    ACCESS_KEY_ID     = "postgres"
    ACCESS_SECRET_KEY = local.backup_keys.postgres
  }
  data_wo_revision = 1
}

resource "kubernetes_secret_v1" "velero_s3" {
  metadata {
    name      = "velero-s3"
    namespace = kubernetes_namespace_v1.velero.metadata[0].name
  }
  data_wo = {
    cloud = "[default]\naws_access_key_id=velero\naws_secret_access_key=${local.backup_keys.velero}\n"
  }
  data_wo_revision = 1
}

# ---- database backups: CloudNativePG's Barman Cloud plugin --------------------
# Runs next to the CloudNativePG operator. It adds a sidecar to each Postgres
# pod that ships every finished WAL file (the database's change log) and the
# base backups to the `postgres` bucket. Our ObjectStore and ScheduledBackup
# are app config: platform/local/manifests/payments-db/backup.yaml.
resource "helm_release" "barman_cloud" {
  name       = "barman-cloud"
  namespace  = kubernetes_namespace_v1.cnpg_system.metadata[0].name
  repository = "https://cloudnative-pg.io/charts"
  chart      = "plugin-barman-cloud"
  version    = "0.9.0" # plugin v0.16.0

  wait    = true
  timeout = 300

  values = [yamlencode({
    image        = { tag = "v0.16.0@sha256:6404a416718bd7aad943c67a25a7bb20d0558b43edfeab0bf167f013ca435882" }
    sidecarImage = { tag = "v0.16.0@sha256:c669259e20ed1e11fad821f735c396c19d929985aa05b9544b13ecc8b5a386d0" }
    resources = {
      requests = { cpu = "10m", memory = "64Mi" }
      limits   = { memory = "128Mi" }
    }
  })]

  # The operator talks to the plugin over mutual TLS: cert-manager issues
  # both certificates. Needs the operator's CRDs too.
  depends_on = [helm_release.cnpg, helm_release.cert_manager]
}

# ---- Kubernetes objects: Velero -----------------------------------------------
resource "kubernetes_namespace_v1" "velero" {
  metadata {
    name = "velero"
    # No node-agent (it would need host access), so Velero meets "restricted".
    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })
    annotations = {
      description = "Velero: backups of Kubernetes objects"
    }
  }
}

resource "helm_release" "velero" {
  name       = "velero"
  namespace  = kubernetes_namespace_v1.velero.metadata[0].name
  repository = "https://vmware-tanzu.github.io/helm-charts"
  chart      = "velero"
  version    = "12.2.5" # Velero 1.18.2

  wait    = true
  timeout = 300

  values = [
    file("${path.module}/values/velero.yaml"),
    yamlencode({
      configuration = {
        backupStorageLocation = [{
          name     = "default"
          provider = "aws"
          bucket   = "velero"
          default  = true
          config = {
            region           = "us-east-1" # required by the S3 client; SeaweedFS ignores it
            s3ForcePathStyle = "true"      # bucket in the path, not a sub-domain
            s3Url            = local.backup_store_url
          }
        }]
      }
    }),
  ]

  # The pod mounts the credentials; the ServiceMonitor and alert rules need
  # the Prometheus Operator's CRDs.
  depends_on = [kubernetes_secret_v1.velero_s3, helm_release.kube_prometheus_stack]
}
