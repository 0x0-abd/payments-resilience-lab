output "app_namespaces" {
  description = "Namespaces created for our workloads."
  value       = sort([for ns in kubernetes_namespace_v1.app : ns.metadata[0].name])
}

output "cnpg_chart_version" {
  description = "Installed CloudNativePG chart version."
  value       = helm_release.cnpg.version
}
