# Run `make help` for the list of targets.

# Images are tagged with the git commit, never `latest`, so every running pod
# maps to an exact commit. Uncommitted or untracked files in the service's
# folder add `-dirty`. $(call tag,<folder>) gives the tag for one service.
tag = $(shell git rev-parse --short HEAD)$(shell [ -z "$$(git status --porcelain -- $(1))" ] || echo -dirty)

IMAGE     ?= payments-api
TAG       ?= $(call tag,app)
ACQ_IMAGE ?= mock-acquirer
ACQ_TAG   ?= $(call tag,mock-acquirer)

# Throwaway Postgres for the API's integration tests. Same major/minor version
# as the cluster's database (platform/local/manifests/payments-db/cluster.yaml).
TEST_DB       := payments-test-db
TEST_DB_IMAGE := postgres:18.7-alpine

# Sloth turns the SLO spec into Prometheus rules. Run from its image: nothing
# to install.
SLOTH_IMAGE := ghcr.io/slok/sloth:v0.16.0
SLO_SPEC    := platform/local/slo/payments-api.yaml
SLO_RULES   := platform/local/manifests/payments-api/slo-rules.yaml

CLUSTER   ?= payments
# Docker network shared by the cluster's nodes and the backup store (outside
# the cluster). Fixed subnet: the store gets a fixed address (172.29.0.250);
# Docker hands out automatic addresses only from the lower half.
LAB_NET   := payments-lab
MANIFESTS := platform/local/manifests
TF        := terraform -chdir=platform/local/terraform

.PHONY: help test build run cluster stop start destroy platform platform-plan platform-test \
        import deploy undeploy acquirer-build acquirer-deploy acquirer-undeploy acquirer-forward \
        test-db test-db-stop db-delete grafana prometheus slo slo-check load-slo deny \
        apply acquirer-apply e2e vault-init vault-config ca netpol \
        network backup-store vault-snapshot

help: ## List targets
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-17s %s\n", $$1, $$2}'

test: test-db ## Format check, lint and tests for the API and the mock acquirer
	cd app && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
	cd mock-acquirer && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test

# Starts the test database if it isn't running, then waits until it accepts
# connections. Port 55432 on 127.0.0.1 only. Data is lost when it stops (--rm).
test-db: ## Start the throwaway test Postgres (port 55432)
	@docker inspect $(TEST_DB) >/dev/null 2>&1 || docker run -d --rm --name $(TEST_DB) \
	  -e POSTGRES_PASSWORD=test -p 127.0.0.1:55432:5432 $(TEST_DB_IMAGE) >/dev/null
	@until docker exec $(TEST_DB) pg_isready -U postgres -q; do sleep 1; done
	@echo "test database ready on 127.0.0.1:55432"

test-db-stop: ## Stop and delete the test Postgres
	docker stop $(TEST_DB)

# Supply-chain checks (deny.toml): known vulnerabilities, licences, sources.
# Install once: cargo install --locked cargo-deny
deny: ## Check both crates' dependencies with cargo-deny
	cargo deny --manifest-path app/Cargo.toml check
	cargo deny --manifest-path mock-acquirer/Cargo.toml check

build: ## Build the API image, tagged with the git commit
	docker build -t $(IMAGE):$(TAG) app
	@echo "built $(IMAGE):$(TAG)"

# --stop-timeout: how long `docker stop` waits after SIGTERM before SIGKILL.
# Docker's default here is ~3 s, shorter than our 5 s drain, so set it to the
# same 30 s Kubernetes gives a pod (terminationGracePeriodSeconds).
run: build ## Run the API image locally on port 8080 (Ctrl-C stops it)
	docker run --rm -it -p 8080:8080 --stop-timeout 30 --name payments-api $(IMAGE):$(TAG)

# ---- local cluster (k3d) ----------------------------------------------------

# k3d joins this network (k3d-config.yaml) instead of creating its own, and
# never deletes a network it didn't create: `make destroy` leaves it, and the
# backup store on it, untouched.
network: ## Create the Docker network for the cluster and the backup store (once)
	@docker network inspect $(LAB_NET) >/dev/null 2>&1 \
	  || docker network create --subnet 172.29.0.0/24 --ip-range 172.29.0.0/25 $(LAB_NET)

cluster: network ## Create the k3d cluster (does nothing if it exists)
	@k3d cluster list $(CLUSTER) >/dev/null 2>&1 \
	  && echo "cluster $(CLUSTER) already exists" \
	  || k3d cluster create --config platform/local/k3d-config.yaml

stop: ## Stop the cluster, keeping its state (frees RAM)
	k3d cluster stop $(CLUSTER)

start: ## Start a stopped cluster
	k3d cluster start $(CLUSTER)

# The Terraform state still lists the old cluster's objects afterwards. That's
# fine: the next `make platform` finds them missing and creates them again.
destroy: ## Delete the cluster and everything in it
	k3d cluster delete $(CLUSTER)

# ---- platform (Terraform: namespaces, later operators and monitoring) -------

platform: backup-store ## Create/update the platform in the cluster (shows the plan, asks before applying)
	$(TF) init -input=false
	$(TF) apply

platform-plan: backup-store ## Show what `make platform` would change, without changing anything
	$(TF) init -input=false
	$(TF) plan

platform-test: ## Run the Terraform tests for the platform and Vault config (mocked, no cluster needed)
	@for dir in platform/local/terraform platform/local/vault; do \
	  echo "== $$dir"; \
	  terraform -chdir=$$dir init -input=false -backend=false >/dev/null && \
	  terraform -chdir=$$dir fmt -check -recursive && \
	  terraform -chdir=$$dir validate && \
	  terraform -chdir=$$dir test || exit 1; \
	done

# ---- backups (Phase 5) --------------------------------------------------------

# SeaweedFS in a container outside the cluster, buckets with Object Lock,
# one S3 key per bucket in .secrets/backup-store/. Terraform reads the keys,
# so `make platform` runs this first. Safe to rerun.
backup-store: network ## Start the backup store (S3, Object Lock) outside the cluster
	bash scripts/backup-store.sh

vault-snapshot: ## Upload a snapshot of Vault's data to the backup store
	bash scripts/vault-snapshot.sh

# ---- Vault (installed by `make platform`; starts sealed and empty) ----------

vault-init: ## Initialise Vault once (keys → .secrets/, gitignored) and unseal it; rerun after restarts
	bash scripts/vault-init.sh

vault-config: ## Apply transit key, policies and Kubernetes login to Vault (asks before applying)
	bash scripts/vault-config.sh

ca: ## Save our internal CA certificate to .secrets/internal-ca.crt (for curl --cacert)
	@mkdir -p .secrets
	kubectl -n payments get configmap internal-ca -o jsonpath='{.data.ca\.crt}' > .secrets/internal-ca.crt
	@echo "saved .secrets/internal-ca.crt"

# ---- payments API (plain YAML; namespaces come from `make platform`) --------

import: build ## Build the API image and copy it into the cluster's nodes
	k3d image import $(IMAGE):$(TAG) --cluster $(CLUSTER)

deploy: import apply ## Build, import and deploy the database and the API (run `make platform` first)

# The database comes first: the API runs its migrations at startup and exits
# if Postgres isn't there. `wait` blocks until the operator reports it Ready.
# `apply` alone uses an image already in the cluster (CI imports the scanned one).
#
# Backups: the database archives into its own folder in the `postgres` bucket
# (serverName). An existing database keeps its folder; a new one gets
# payments-db-<creation time>, so it never collides with an old database's WAL.
apply: netpol ## Apply the database and API manifests for payments-api:$(TAG), no build
	kubectl apply -f $(MANIFESTS)/payments-db/backup.yaml
	@server=$$(kubectl -n payments get cluster payments-db \
	  -o jsonpath='{.spec.plugins[0].parameters.serverName}' 2>/dev/null || true); \
	[ -n "$$server" ] || server=payments-db-$$(date -u +%Y%m%d%H%M%S); \
	echo "database backup folder: s3://postgres/$$server/"; \
	sed "s|__SERVER_NAME__|$$server|" $(MANIFESTS)/payments-db/cluster.yaml | kubectl apply -f -
	kubectl apply -f $(MANIFESTS)/payments-db/podmonitor.yaml
	kubectl -n payments wait cluster/payments-db --for=condition=Ready --timeout=300s
	kubectl apply -f $(MANIFESTS)/payments-db/scheduled-backup.yaml
	kubectl apply -f $(MANIFESTS)/payments-api/serviceaccount.yaml
	sed 's|__TAG__|$(TAG)|' $(MANIFESTS)/payments-api/deployment.yaml | kubectl apply -f -
	kubectl apply -f $(MANIFESTS)/payments-api/service.yaml -f $(MANIFESTS)/payments-api/ingress.yaml \
	  -f $(MANIFESTS)/payments-api/servicemonitor.yaml -f $(SLO_RULES) -f $(MANIFESTS)/payments-api/alerts.yaml
	@# Grafana loads any ConfigMap labelled grafana_dashboard=1 (any namespace).
	kubectl -n payments create configmap payments-slo-dashboard \
	  --from-file=$(MANIFESTS)/payments-api/dashboard-slo.json --dry-run=client -o yaml \
	  | kubectl label --local -f - grafana_dashboard=1 -o yaml | kubectl apply -f -
	kubectl -n payments rollout status deployment/payments-api --timeout=120s

# NetworkPolicies: default deny in payments, vault and acquirer, plus the
# allowed connections. The Kubernetes API server and the backup store aren't
# pods, so the rules name them by address: read here from the cluster (their
# EndpointSlices) and filled into the placeholders. Runs before the database is applied, so it
# starts under the same rules it will always run with.
netpol: ## Apply the NetworkPolicies (default deny + allowed connections)
	@ip=$$(kubectl get endpointslice -n default -l kubernetes.io/service-name=kubernetes \
	  -o jsonpath='{.items[0].endpoints[0].addresses[0]}'); \
	port=$$(kubectl get endpointslice -n default -l kubernetes.io/service-name=kubernetes \
	  -o jsonpath='{.items[0].ports[0].port}'); \
	store=$$(kubectl get endpointslice -n backup-store -l kubernetes.io/service-name=s3 \
	  -o jsonpath='{.items[0].endpoints[0].addresses[0]}'); \
	[ -n "$$ip" ] && [ -n "$$store" ] || { echo "address missing: run make platform first"; exit 1; }; \
	echo "Kubernetes API server: $$ip:$$port, backup store: $$store:8333"; \
	for f in $(MANIFESTS)/network-policies/*.yaml; do \
	  sed -e "s|__APISERVER_IP__|$$ip|" -e "s|__APISERVER_PORT__|$$port|" \
	      -e "s|__BACKUP_STORE_IP__|$$store|" "$$f" | kubectl apply -f - || exit 1; \
	done

undeploy: ## Remove the API's objects; the database stays (see db-delete)
	kubectl -n payments delete deployment,service,ingress,servicemonitor,prometheusrule payments-api --ignore-not-found
	kubectl -n payments delete configmap payments-slo-dashboard --ignore-not-found

# Grafana and Prometheus aren't on the Ingress: reach them through a tunnel to
# 127.0.0.1 only. Grafana's admin password is generated into a Secret.
# The rules file is generated and committed, so a review shows exactly which
# alerts change. Never edit it by hand: change the spec and run `make slo`.
slo: ## Regenerate the SLO rules from the Sloth spec
	docker run --rm -v $(CURDIR)/$(dir $(SLO_SPEC)):/slo:ro $(SLOTH_IMAGE) \
	  generate -i /slo/$(notdir $(SLO_SPEC)) > $(SLO_RULES)

slo-check: ## Fail if the committed SLO rules don't match the spec (for CI)
	docker run --rm -v $(CURDIR)/$(dir $(SLO_SPEC)):/slo:ro $(SLOTH_IMAGE) \
	  generate -i /slo/$(notdir $(SLO_SPEC)) | diff -u $(SLO_RULES) - && echo "SLO rules up to date"

# Needs `make acquirer-forward` in another terminal (the test switches the
# acquirer's faults on and off). Durations: BASELINE=2m FAULT=15m RECOVERY=5m make load-slo
e2e: ## Smoke-test the running cluster through the ingress (payments, logs, monitoring)
	bash scripts/e2e.sh

load-slo: ## k6: healthy → acquirer outage → recovery; checks the SLO moves (~35 min)
	k6 run load/slo-burn.js

grafana: ## Open Grafana on http://localhost:3000 (prints the admin password)
	@printf 'user: admin\npassword: '; kubectl -n observability get secret kube-prometheus-stack-grafana \
	  -o jsonpath='{.data.admin-password}' | base64 -d; echo
	kubectl -n observability port-forward svc/kube-prometheus-stack-grafana 3000:80

prometheus: ## Open Prometheus on http://localhost:9090
	kubectl -n observability port-forward svc/kube-prometheus-stack-prometheus 9090:9090

db-delete: ## Delete the database AND ITS DATA (asks first)
	@read -p "Delete payments-db and all its data? [y/N] " ok && [ "$$ok" = y ]
	kubectl -n payments delete cluster payments-db --ignore-not-found

# ---- mock acquirer (simulated third party, namespace `acquirer`) ------------

acquirer-build: ## Build the mock acquirer image
	docker build -t $(ACQ_IMAGE):$(ACQ_TAG) mock-acquirer
	@echo "built $(ACQ_IMAGE):$(ACQ_TAG)"

acquirer-deploy: acquirer-build ## Build, import and deploy the mock acquirer
	k3d image import $(ACQ_IMAGE):$(ACQ_TAG) --cluster $(CLUSTER)
	$(MAKE) acquirer-apply

acquirer-apply: ## Apply the mock acquirer's manifests for mock-acquirer:$(ACQ_TAG), no build
	sed 's|__TAG__|$(ACQ_TAG)|' $(MANIFESTS)/mock-acquirer/deployment.yaml | kubectl apply -f -
	kubectl apply -f $(MANIFESTS)/mock-acquirer/service.yaml -f $(MANIFESTS)/mock-acquirer/servicemonitor.yaml
	kubectl -n acquirer rollout status deployment/mock-acquirer --timeout=120s

acquirer-undeploy: ## Remove the mock acquirer's objects
	kubectl -n acquirer delete deployment,service,servicemonitor mock-acquirer --ignore-not-found

# localhost:8180 → the acquirer's API (8080), localhost:8181 → its fault panel (8081).
# The fault panel listens on 127.0.0.1 inside the pod, so port-forward is the
# only way in. Leave it running in its own terminal; Ctrl-C closes it.
acquirer-forward: ## Forward the acquirer to localhost: 8180 API, 8181 fault panel (keep running)
	kubectl -n acquirer port-forward deployment/mock-acquirer 8180:8080 8181:8081
