# `terraform test` with a mocked provider: no Vault needed, runs in CI.
# Each security property of the Vault setup becomes a check that fails the
# build if someone weakens it.

mock_provider "vault" {}

run "api_can_encrypt_and_hmac_but_never_decrypt" {
  command = plan

  assert {
    condition     = strcontains(vault_policy.payments_api.policy, "transit/encrypt/card-pan") && strcontains(vault_policy.payments_api.policy, "transit/hmac/card-pan")
    error_message = "The API needs encrypt and HMAC on card-pan."
  }

  assert {
    condition     = !strcontains(vault_policy.payments_api.policy, "decrypt") && !strcontains(vault_policy.payments_api.policy, "rewrap") && !strcontains(vault_policy.payments_api.policy, "*")
    error_message = "The API's policy must not allow decrypt, rewrap or wildcards (PCI-DSS 3.5: least access to card data)."
  }

  assert {
    condition     = vault_kubernetes_auth_backend_role.payments_api.token_policies == toset(["payments-api"]) && vault_kubernetes_auth_backend_role.payments_api.token_no_default_policy
    error_message = "The API's Vault token must carry only the payments-api policy."
  }
}

run "only_the_api_service_account_can_log_in" {
  command = plan

  assert {
    condition     = vault_kubernetes_auth_backend_role.payments_api.bound_service_account_names == toset(["payments-api"]) && vault_kubernetes_auth_backend_role.payments_api.bound_service_account_namespaces == toset(["payments"])
    error_message = "The payments-api role must be bound to service account payments/payments-api only."
  }

  assert {
    condition     = vault_kubernetes_auth_backend_role.payments_api.audience == "vault"
    error_message = "Pod tokens must be minted for audience \"vault\"."
  }

  assert {
    condition     = vault_kubernetes_auth_backend_role.payments_api.token_max_ttl <= 3600
    error_message = "API tokens must be short-lived (≤ 1 hour)."
  }
}

run "card_key_cannot_leave_vault_and_rotates" {
  command = plan

  assert {
    condition     = !vault_transit_secret_backend_key.card_pan.exportable && !vault_transit_secret_backend_key.card_pan.allow_plaintext_backup && !vault_transit_secret_backend_key.card_pan.deletion_allowed
    error_message = "The card-pan key must not be exportable, backed up in plaintext or deletable."
  }

  assert {
    condition     = vault_transit_secret_backend_key.card_pan.auto_rotate_period > 0 && vault_transit_secret_backend_key.card_pan.auto_rotate_period <= 90 * 24 * 3600
    error_message = "The card-pan key must rotate at least every 90 days (PCI-DSS 3.6.4)."
  }
}

run "audit_log_is_on" {
  command = plan

  assert {
    condition     = vault_audit.stdout.type == "file"
    error_message = "Vault's audit log must be enabled (PCI-DSS Req 10)."
  }
}

run "refuses_a_remote_vault" {
  command = plan

  variables {
    vault_addr = "https://vault.example.com:8200"
  }

  expect_failures = [var.vault_addr]
}
