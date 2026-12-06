# `terraform test` with a mocked provider: no cluster needed, runs in CI.
# Turns a security setting into a check that fails the build if removed.

mock_provider "kubernetes" {}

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
