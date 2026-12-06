output "app_namespaces" {
  description = "Namespaces created for our workloads."
  value       = sort([for ns in kubernetes_namespace_v1.app : ns.metadata[0].name])
}
