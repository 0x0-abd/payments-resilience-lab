{{/*
The parts that differ between the two copies of each policy.
  enforce: refuse (Deny); if Kyverno can't answer, refuse too (fail closed).
  audit:   only report; if Kyverno can't answer, let the pod in (fail open),
           so a Kyverno outage can't block third-party tools.
Kubernetes' own namespaces are excluded by Kyverno's webhook (values/kyverno.yaml).
*/}}
{{- define "mode.spec" -}}
{{- $enforce := eq .mode "enforce" -}}
validationActions: [{{ ternary "Deny" "Audit" $enforce }}]
failurePolicy: {{ ternary "Fail" "Ignore" $enforce }}
# Also check Deployments, StatefulSets, Jobs...: a bad Deployment is refused
# at `kubectl apply`, instead of failing silently when it creates pods.
autogen:
  podControllers:
    controllers: [deployments, statefulsets, daemonsets, jobs, cronjobs]
evaluation:
  background:
    enabled: true      # existing pods are re-checked too → PolicyReports
matchConstraints:
  resourceRules:
    - apiGroups: [""]
      apiVersions: [v1]
      operations: [CREATE, UPDATE]
      resources: [pods]
  namespaceSelector:
    matchExpressions:
      - key: kubernetes.io/metadata.name
        operator: {{ ternary "In" "NotIn" $enforce }}
        values: {{ toJson .namespaces }}
variables:
  # Init containers too: they run the same way, with the same images.
  - name: containers
    expression: >-
      object.spec.containers +
      (has(object.spec.initContainers) ? object.spec.initContainers : [])
{{- end -}}
