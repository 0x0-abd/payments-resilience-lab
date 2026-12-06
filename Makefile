# Run `make help` for the list of targets.

IMAGE ?= payments-api
# Images are tagged with the git commit, never `latest`, so every running pod
# maps to an exact commit. Uncommitted or untracked files under app/ add `-dirty`.
TAG   ?= $(shell git rev-parse --short HEAD)$(shell [ -z "$$(git status --porcelain -- app)" ] || echo -dirty)

CLUSTER ?= payments
MANIFESTS := platform/local/manifests

.PHONY: help test build run cluster stop start destroy import deploy undeploy

help: ## List targets
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-8s %s\n", $$1, $$2}'

test: ## Format check, lint and tests for the API
	cd app && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test

build: ## Build the API image, tagged with the git commit
	docker build -t $(IMAGE):$(TAG) app
	@echo "built $(IMAGE):$(TAG)"

# --stop-timeout: how long `docker stop` waits after SIGTERM before SIGKILL.
# Docker's default here is ~3 s, shorter than our 5 s drain, so set it to the
# same 30 s Kubernetes gives a pod (terminationGracePeriodSeconds).
run: build ## Run the image locally on port 8080 (Ctrl-C stops it)
	docker run --rm -it -p 8080:8080 --stop-timeout 30 --name payments-api $(IMAGE):$(TAG)

# ---- local cluster (k3d) ----------------------------------------------------

cluster: ## Create the k3d cluster (does nothing if it exists)
	@k3d cluster list $(CLUSTER) >/dev/null 2>&1 \
	  && echo "cluster $(CLUSTER) already exists" \
	  || k3d cluster create --config platform/local/k3d-config.yaml

stop: ## Stop the cluster, keeping its state (frees RAM)
	k3d cluster stop $(CLUSTER)

start: ## Start a stopped cluster
	k3d cluster start $(CLUSTER)

destroy: ## Delete the cluster and everything in it
	k3d cluster delete $(CLUSTER)

import: build ## Build the image and copy it into the cluster's nodes
	k3d image import $(IMAGE):$(TAG) --cluster $(CLUSTER)

deploy: import ## Build, import and deploy the API to the cluster, wait for rollout
	kubectl apply -f $(MANIFESTS)/namespace.yaml
	sed 's|__TAG__|$(TAG)|' $(MANIFESTS)/deployment.yaml | kubectl apply -f -
	kubectl apply -f $(MANIFESTS)/service.yaml -f $(MANIFESTS)/ingress.yaml
	kubectl -n payments rollout status deployment/payments-api --timeout=120s

undeploy: ## Remove the API (deletes the payments namespace and everything in it)
	kubectl delete namespace payments --ignore-not-found
