variable "kubeconfig_path" {
  description = "Path to the kubeconfig file that k3d writes."
  type        = string
  default     = "~/.kube/config"
}

variable "kube_context" {
  description = "kubeconfig context to deploy into."
  type        = string
  default     = "k3d-payments"

  # Safety catch: this configuration is only for the local k3d cluster.
  # A wrong current context (e.g. a real cluster) can't be targeted by accident.
  validation {
    condition     = startswith(var.kube_context, "k3d-")
    error_message = "This Terraform is for the local k3d cluster only: kube_context must start with \"k3d-\"."
  }
}
