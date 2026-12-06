# Terraform for the local platform: what runs *inside* the k3d cluster.
# The cluster itself is created by the k3d CLI (`make cluster`).
terraform {
  required_version = ">= 1.17"

  required_providers {
    kubernetes = {
      source  = "hashicorp/kubernetes"
      version = "~> 3.6" # any 3.x from 3.6; never jumps to 4.0 by itself
    }
    helm = {
      source  = "hashicorp/helm"
      version = "~> 3.3"
    }
  }

  # No backend block → state is stored locally in terraform.tfstate (gitignored).
  # Fine for one laptop. In a team: a remote backend (S3 + locking) so state is
  # shared, locked and never on one person's disk.
}
