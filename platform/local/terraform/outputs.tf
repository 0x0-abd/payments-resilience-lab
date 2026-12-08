output "app_namespaces" {
  description = "Namespaces created for our workloads."
  value       = sort([for ns in kubernetes_namespace_v1.app : ns.metadata[0].name])
}

output "cnpg_chart_version" {
  description = "Installed CloudNativePG chart version."
  value       = helm_release.cnpg.version
}

output "observability_chart_versions" {
  description = "Installed observability chart versions."
  value = {
    kube_prometheus_stack = helm_release.kube_prometheus_stack.version
    loki                  = helm_release.loki.version
    alloy                 = helm_release.alloy.version
  }
}

output "security_chart_versions" {
  description = "Installed PKI and Vault chart versions."
  value = {
    cert_manager  = helm_release.cert_manager.version
    trust_manager = helm_release.trust_manager.version
    vault         = helm_release.vault.version
  }
}
