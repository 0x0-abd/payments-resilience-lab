# Connects to the cluster through the kubeconfig entry k3d created.
# config_context is explicit, so `kubectl config use-context` elsewhere
# can't change which cluster Terraform talks to.
provider "kubernetes" {
  config_path    = var.kubeconfig_path
  config_context = var.kube_context
}
