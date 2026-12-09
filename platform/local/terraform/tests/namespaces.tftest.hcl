# `terraform test` with a mocked provider: no cluster needed, runs in CI.
# Turns a security setting into a check that fails the build if removed.

mock_provider "kubernetes" {}
mock_provider "helm" {}

# Fake S3 keys (the real ones come from `make backup-store`, gitignored).
variables {
  backup_store_keys_file = "tests/fixtures/backup-keys.json"
}

run "app_namespaces_enforce_restricted_pod_security" {
  command = plan

  assert {
    condition = alltrue([
      for ns in kubernetes_namespace_v1.app :
      ns.metadata[0].labels["pod-security.kubernetes.io/enforce"] == "restricted"
    ])
    error_message = "Every app namespace must enforce Pod Security \"restricted\" (PCI-DSS Req 2)."
  }

  assert {
    condition     = toset(keys(kubernetes_namespace_v1.app)) == toset(["payments", "acquirer"])
    error_message = "Expected exactly the payments and acquirer namespaces."
  }
}

run "refuses_a_non_k3d_context" {
  command = plan

  variables {
    kube_context = "prod-cluster"
  }

  expect_failures = [var.kube_context]
}

run "cnpg_operator_is_restricted_and_has_limits" {
  command = plan

  assert {
    condition     = kubernetes_namespace_v1.cnpg_system.metadata[0].labels["pod-security.kubernetes.io/enforce"] == "restricted"
    error_message = "The cnpg-system namespace must enforce Pod Security \"restricted\"."
  }

  assert {
    condition     = can(yamldecode(helm_release.cnpg.values[0]).resources.limits.memory)
    error_message = "The CloudNativePG operator must have resource limits."
  }
}

run "observability_is_restricted_and_pinned" {
  command = plan

  assert {
    condition     = kubernetes_namespace_v1.observability.metadata[0].labels["pod-security.kubernetes.io/enforce"] == "restricted"
    error_message = "The observability namespace must enforce Pod Security \"restricted\"."
  }

  assert {
    condition = alltrue([
      for r in [helm_release.kube_prometheus_stack, helm_release.loki, helm_release.alloy] :
      can(regex("^[0-9]+\\.[0-9]+\\.[0-9]+$", r.version))
    ])
    error_message = "Every observability chart must be pinned to an exact version."
  }

  assert {
    condition     = yamldecode(helm_release.kube_prometheus_stack.values[0]).nodeExporter.enabled == false
    error_message = "node-exporter needs host access, which \"restricted\" forbids."
  }
}

run "security_components_are_restricted_and_pinned" {
  command = plan

  assert {
    condition = alltrue([
      for ns in [kubernetes_namespace_v1.cert_manager, kubernetes_namespace_v1.vault] :
      ns.metadata[0].labels["pod-security.kubernetes.io/enforce"] == "restricted"
    ])
    error_message = "cert-manager and vault namespaces must enforce Pod Security \"restricted\"."
  }

  assert {
    condition = alltrue([
      for r in [helm_release.cert_manager, helm_release.trust_manager, helm_release.vault] :
      can(regex("^v?[0-9]+\\.[0-9]+\\.[0-9]+$", r.version))
    ])
    error_message = "cert-manager, trust-manager and Vault charts must be pinned to an exact version."
  }

  assert {
    condition     = yamldecode(helm_release.vault.values[0]).global.tlsDisable == false
    error_message = "Vault must serve TLS: card numbers travel API → Vault."
  }

  assert {
    condition     = !strcontains(yamldecode(helm_release.vault.values[0]).server.standalone.config, "tls_disable")
    error_message = "Vault's listener must not disable TLS."
  }

  assert {
    condition     = yamldecode(helm_release.vault.values[0]).server.image.tag != "latest"
    error_message = "Vault's image must be pinned."
  }

  assert {
    condition     = toset(yamldecode(file("values/trust-manager.yaml")).app.targetNamespaces) == toset(local.trust_namespaces)
    error_message = "trust-manager's targetNamespaces must match the trust bundle's namespaces."
  }
}

run "admission_policy_covers_our_namespaces" {
  command = plan

  assert {
    condition     = kubernetes_namespace_v1.kyverno.metadata[0].labels["pod-security.kubernetes.io/enforce"] == "restricted"
    error_message = "The kyverno namespace must enforce Pod Security \"restricted\"."
  }

  assert {
    condition     = can(regex("^[0-9]+\\.[0-9]+\\.[0-9]+$", helm_release.kyverno.version))
    error_message = "The Kyverno chart must be pinned to an exact version."
  }

  # Every namespace we run workloads in must be in Enforce mode: adding a new
  # app namespace without it fails here.
  assert {
    condition = alltrue([
      for ns in concat(keys(local.app_namespaces), [kubernetes_namespace_v1.vault.metadata[0].name]) :
      contains(yamldecode(helm_release.admission_policies.values[0]).enforceNamespaces, ns)
    ])
    error_message = "Kyverno must enforce in every app namespace and in vault."
  }
}

run "backups_are_restricted_pinned_and_objects_only" {
  command = plan

  assert {
    condition = alltrue([
      for ns in [kubernetes_namespace_v1.velero, kubernetes_namespace_v1.backup_store] :
      ns.metadata[0].labels["pod-security.kubernetes.io/enforce"] == "restricted"
    ])
    error_message = "The velero and backup-store namespaces must enforce Pod Security \"restricted\"."
  }

  assert {
    condition = alltrue([
      for r in [helm_release.velero, helm_release.barman_cloud] :
      can(regex("^[0-9]+\\.[0-9]+\\.[0-9]+$", r.version))
    ])
    error_message = "The Velero and Barman Cloud charts must be pinned to an exact version."
  }

  # No node-agent: it is a privileged DaemonSet with host access.
  assert {
    condition     = yamldecode(helm_release.velero.values[0]).deployNodeAgent == false
    error_message = "Velero must not deploy its node-agent (host access); the database backs itself up."
  }

  assert {
    condition     = yamldecode(helm_release.velero.values[1]).configuration.backupStorageLocation[0].config.s3Url == "http://s3.backup-store.svc:8333"
    error_message = "Velero must store backups in the backup store outside the cluster."
  }

  assert {
    condition     = tolist(kubernetes_endpoint_slice_v1.backup_store.endpoint[0].addresses) == tolist(["172.29.0.250"])
    error_message = "s3.backup-store.svc must point at the SeaweedFS container (scripts/backup-store.sh)."
  }
}
