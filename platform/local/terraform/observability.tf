# Observability: metrics (Prometheus), dashboards (Grafana), alerts
# (Alertmanager), logs (Loki, collected by Alloy). Mapped to DORA Art. 10
# (detection) and PCI-DSS Req 10 (logging and monitoring).
#
# Each chart's settings are in values/<chart>.yaml, with comments. Versions are
# pinned; upgrades are deliberate.

resource "kubernetes_namespace_v1" "observability" {
  metadata {
    name = "observability"
    # Every component runs non-root without host access, so "restricted" holds
    # here too. (That's why node-exporter is off and Alloy reads logs through
    # the Kubernetes API: see the values files.)
    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })
    annotations = {
      description = "Prometheus, Grafana, Alertmanager, Loki, Alloy"
    }
  }
}

locals {
  observability_ns = kubernetes_namespace_v1.observability.metadata[0].name
}

resource "helm_release" "kube_prometheus_stack" {
  name       = "kube-prometheus-stack"
  namespace  = local.observability_ns
  repository = "https://prometheus-community.github.io/helm-charts"
  chart      = "kube-prometheus-stack"
  version    = "94.5.0" # Prometheus Operator v0.95.2

  values = [file("${path.module}/values/kube-prometheus-stack.yaml")]

  # Several images to pull on first install.
  wait    = true
  timeout = 600
}

resource "helm_release" "loki" {
  name = "loki"
  # The open-source Loki chart now lives in the grafana-community repo; the
  # grafana/loki chart in Grafana's repo is for Grafana Enterprise Logs.
  namespace  = local.observability_ns
  repository = "https://grafana-community.github.io/helm-charts"
  chart      = "loki"
  version    = "21.6.6" # Loki 3.7.11

  values = [file("${path.module}/values/loki.yaml")]

  wait    = true
  timeout = 600
}

resource "helm_release" "alloy" {
  name       = "alloy"
  namespace  = local.observability_ns
  repository = "https://grafana.github.io/helm-charts"
  chart      = "alloy"
  version    = "1.16.0" # Alloy v1.22.0

  values = [file("${path.module}/values/alloy.yaml")]

  wait    = true
  timeout = 300

  # Alloy pushes to Loki: install Loki first so no logs are refused at start.
  depends_on = [helm_release.loki]
}
