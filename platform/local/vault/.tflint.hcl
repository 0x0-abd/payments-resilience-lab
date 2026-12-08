# TFLint: catches Terraform mistakes `terraform validate` doesn't (unused
# declarations, missing version pins, undocumented variables, naming).
# The AWS ruleset is added with the AWS design (Phase 7).
plugin "terraform" {
  enabled = true
  preset  = "all"
}

# Our root module is split by concern (namespaces.tf, cnpg.tf,
# observability.tf) rather than one main.tf: easier to review per component.
rule "terraform_standard_module_structure" {
  enabled = false
}
